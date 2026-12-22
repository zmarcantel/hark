//! Text being typed: one line of it in a dialog, or an item's whole body.

use hark_core::format::characters::is_control;
use ratatui::{
    layout::{Position, Rect},
    style::{Modifier, Style as Drawn},
};
use unicode_segmentation::UnicodeSegmentation;

use super::{
    canvas::{Canvas, Hit, cells, columns_of, scrolled},
    keys::{Code, Key, Modifiers},
};
use hark_core::text::{slice, slice_from, slice_to, width};

mod vim;

use vim::Vim;
pub use vim::{Ask, Mode, Said};

/// A line, and a byte in it where a character begins.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct At {
    pub line: usize,
    pub byte: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct State {
    lines: Vec<String>,
    at: At,
}

/// What was cut or copied. Whole lines are pasted as lines, by vim's keys.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Copied {
    text: String,
    lines: bool,
}

/// Text with a cursor. A selection goes from `mark` to it.
#[derive(Debug, Clone)]
pub struct Typed {
    lines: Vec<String>,
    at: At,
    mark: Option<At>,
    /// Only one line: enter means something else.
    single: bool,
    undone: Vec<State>,
    before: Vec<State>,
    /// What's typed letter by letter is taken back as one.
    typing: bool,
    /// So is all that vim's insert mode does, once there's something: whether there has been yet.
    grouped: Option<bool>,
    copied: Copied,
    offset: usize,
    /// How wide it was last drawn, for up and down in a line that's broken.
    columns: usize,
    page: usize,
    /// Vim's keys, for those who ask for them.
    vim: Option<Vim>,
}

const TAB: &str = "    ";

impl Typed {
    pub fn line(text: &str) -> Typed {
        let mut out = Typed::lines(&text.replace('\n', " "));
        out.single = true;
        out.at = out.end();
        out
    }

    pub fn lines(text: &str) -> Typed {
        Typed {
            lines: text.split('\n').map(str::to_owned).collect(),
            at: At::default(),
            mark: None,
            single: false,
            undone: Vec::new(),
            before: Vec::new(),
            typing: false,
            grouped: None,
            copied: Copied::default(),
            offset: 0,
            columns: usize::MAX,
            page: 10,
            vim: None,
        }
    }

    /// With vim's keys, in normal mode.
    pub fn with_vim(mut self) -> Typed {
        self.vim = Some(Vim::default());
        self
    }

    /// Vim's mode, if it has vim's keys.
    pub fn mode(&self) -> Option<Mode> {
        self.vim.as_ref().map(|v| v.mode)
    }

    /// What's typed so far of a command of vim's.
    pub fn half(&self) -> String {
        self.vim.as_ref().map(Vim::half).unwrap_or_default()
    }

    /// The line being typed for a command of vim's, and what it began with: `:`, `/`, or `?`.
    pub fn prompt(&self) -> Option<(char, &Typed)> {
        self.vim.as_ref().and_then(Vim::prompt)
    }

    /// What a command of vim's asked for, once.
    pub fn asked(&mut self) -> Option<Ask> {
        self.vim.as_mut().and_then(|v| v.ask.take())
    }

    /// What there is to say of the last command.
    pub fn said(&self) -> Option<&Said> {
        self.vim.as_ref().and_then(|v| v.said.as_ref())
    }

    pub fn say(&mut self, text: &str) {
        if let Some(vim) = &mut self.vim {
            vim.said = Some(Said::Told(text.to_owned()));
        }
    }

    /// With what was copied elsewhere.
    pub fn with_copied(mut self, copied: Copied) -> Typed {
        self.copied = copied;
        self
    }

    pub fn copied(&self) -> &Copied {
        &self.copied
    }

    /// The same text and cursor, without what can be taken back.
    fn bare(&self) -> Typed {
        Typed {
            lines: self.lines.clone(),
            at: self.at,
            mark: self.mark,
            columns: self.columns,
            page: self.page,
            ..Typed::lines("")
        }
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    /// Other text, as if it had been typed, so that it can be taken back.
    pub fn replace_all(&mut self, text: &str) {
        self.remember(false);
        self.lines = text.split('\n').map(str::to_owned).collect();
        self.mark = None;
        self.at = if self.single { self.end() } else { self.near(self.at) };
        if let Some(mut vim) = self.vim.take() {
            vim.replaced(self);
            self.vim = Some(vim);
        }
    }

    #[cfg(test)]
    fn at(&self) -> At {
        self.at
    }

    /// The text of the cursor's line before it.
    pub fn before_cursor(&self) -> &str {
        slice_to(self.current(), self.at.byte)
    }

    fn current(&self) -> &str {
        self.lines.get(self.at.line).map(String::as_str).unwrap_or_default()
    }

    fn end(&self) -> At {
        At {
            line: self.lines.len().saturating_sub(1),
            byte: self.lines.last().map_or(0, String::len),
        }
    }

    /// The nearest place there is.
    fn near(&self, at: At) -> At {
        let line = at.line.min(self.lines.len().saturating_sub(1));
        let text = self.lines.get(line).map(String::as_str).unwrap_or_default();
        At {
            line,
            byte: text.floor_char_boundary(at.byte),
        }
    }

    // -- changing ------------------------------------------------------------------------------

    fn remember(&mut self, letter: bool) {
        if self.grouped == Some(true) {
            self.undone.clear();
            return;
        }
        let begins = self.grouped.is_some();
        self.grouped = self.grouped.map(|_| true);
        if begins || !(letter && self.typing) {
            self.before.push(State {
                lines: self.lines.clone(),
                at: self.at,
            });
            let more = self.before.len().saturating_sub(200);
            self.before.drain(..more);
        }
        self.typing = letter;
        self.undone.clear();
    }

    fn travel(&mut self, back: bool) {
        let now = State {
            lines: self.lines.clone(),
            at: self.at,
        };
        let (from, to) = if back {
            (&mut self.before, &mut self.undone)
        } else {
            (&mut self.undone, &mut self.before)
        };
        if let Some(state) = from.pop() {
            to.push(now);
            (self.lines, self.at) = (state.lines, state.at);
            self.mark = None;
        }
        self.typing = false;
    }

    /// What's between two places, the first of them first.
    fn between(&self, start: At, end: At) -> String {
        let line = |n: usize| self.lines.get(n).map(String::as_str).unwrap_or_default();
        if start.line == end.line {
            return slice(line(start.line), start.byte, end.byte).to_owned();
        }
        let between = self.lines.get(start.line + 1..end.line).unwrap_or_default();
        let whole = [slice_from(line(start.line), start.byte)]
            .into_iter()
            .chain(between.iter().map(String::as_str))
            .chain([slice_to(line(end.line), end.byte)]);
        whole.collect::<Vec<_>>().join("\n")
    }

    /// Take out what's between two places, and leave the cursor there.
    fn cut(&mut self, one: At, other: At) -> String {
        let (start, end) = (one.min(other), one.max(other));
        let gone = self.between(start, end);
        let rest = slice_from(
            self.lines.get(end.line).map(String::as_str).unwrap_or_default(),
            end.byte,
        )
        .to_owned();
        if let Some(line) = self.lines.get_mut(start.line) {
            line.truncate(start.byte);
            line.push_str(&rest);
        }
        if end.line > start.line {
            self.lines
                .drain(start.line + 1..=end.line.min(self.lines.len().saturating_sub(1)));
        }
        (self.at, self.mark) = (start, None);
        gone
    }

    fn cut_selection(&mut self) -> Option<String> {
        let mark = self.mark.take().filter(|m| *m != self.at)?;
        Some(self.cut(mark, self.at))
    }

    pub fn insert(&mut self, text: &str) {
        if let Some(mut vim) = self.vim.take() {
            vim.pasted(self, text);
            self.vim = Some(vim);
            return;
        }
        self.remember(text.chars().count() == 1 && text != "\n" && self.mark.is_none());
        self.insert_plain(text);
    }

    /// Insert, as part of a change that's remembered already.
    fn insert_plain(&mut self, text: &str) {
        self.cut_selection();
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let text = if self.single {
            text.replace(['\n', '\t'], " ")
        } else {
            text
        };
        // Pasted text may hold anything: what could control a terminal is never put in a file.
        let text = text.replace(|c: char| !matches!(c, '\n' | '\t') && is_control(c), "");
        let rest = slice_from(self.current(), self.at.byte).to_owned();
        let kept = slice_to(self.current(), self.at.byte).to_owned();
        let mut new: Vec<String> = format!("{kept}{text}").split('\n').map(str::to_owned).collect();
        let at = At {
            line: self.at.line + new.len() - 1,
            byte: new.last().map_or(0, String::len),
        };
        if let Some(last) = new.last_mut() {
            last.push_str(&rest);
        }
        let here = self.at.line.min(self.lines.len());
        self.lines.splice(here..(here + 1).min(self.lines.len()), new);
        self.at = at;
    }

    /// Select it all, so that typing replaces it.
    pub fn select_all(&mut self) {
        self.mark = Some(At::default());
        self.at = self.end();
    }

    /// Put `text` in place of the last `bytes` before the cursor.
    pub fn complete(&mut self, bytes: usize, text: &str) {
        if let Some(mut vim) = self.vim.take() {
            vim.completed(self, bytes, text);
            self.vim = Some(vim);
            return;
        }
        self.remember(false);
        let start = At {
            byte: self.at.byte.saturating_sub(bytes),
            ..self.at
        };
        self.cut(self.near(start), self.at);
        self.typing = false;
        let before = self.before.clone();
        self.insert(text);
        self.before = before;
    }

    fn remove(&mut self, to: At) {
        self.remember(false);
        if self.cut_selection().is_none() {
            self.cut(self.at, to);
        }
    }

    // -- moving --------------------------------------------------------------------------------

    fn left(&self) -> At {
        match slice_to(self.current(), self.at.byte).graphemes(true).next_back() {
            Some(g) => At {
                byte: self.at.byte - g.len(),
                ..self.at
            },
            None if self.at.line == 0 => self.at,
            None => At {
                line: self.at.line - 1,
                byte: self.lines.get(self.at.line - 1).map_or(0, String::len),
            },
        }
    }

    fn right(&self) -> At {
        match slice_from(self.current(), self.at.byte).graphemes(true).next() {
            Some(g) => At {
                byte: self.at.byte + g.len(),
                ..self.at
            },
            None if self.at.line + 1 >= self.lines.len() => self.at,
            None => At {
                line: self.at.line + 1,
                byte: 0,
            },
        }
    }

    fn word_left(&self) -> At {
        let before = slice_to(self.current(), self.at.byte);
        if before.is_empty() {
            return self.left();
        }
        let word = before.trim_end().rfind(|c: char| !c.is_alphanumeric() && c != '_');
        let kept = before.trim_end();
        let byte = word.map_or(0, |n| {
            n + kept.get(n..).and_then(|r| r.chars().next()).map_or(0, char::len_utf8)
        });
        At {
            byte: if byte == kept.len() {
                byte.saturating_sub(kept.chars().next_back().map_or(0, char::len_utf8))
            } else {
                byte
            },
            ..self.at
        }
    }

    fn word_right(&self) -> At {
        let after = slice_from(self.current(), self.at.byte);
        if after.is_empty() {
            return self.right();
        }
        let space = after.len() - after.trim_start().len();
        let rest = slice_from(after, space);
        let word = rest
            .find(|c: char| !c.is_alphanumeric() && c != '_')
            .unwrap_or(rest.len());
        let word = if word == 0 {
            rest.chars().next().map_or(0, char::len_utf8)
        } else {
            word
        };
        At {
            byte: self.at.byte + space + word,
            ..self.at
        }
    }

    /// The bytes of each piece that a line is broken into to fit.
    fn pieces(line: &str, columns: usize) -> Vec<(usize, usize)> {
        if width(line) < columns || columns == 0 {
            return vec![(0, line.len())];
        }
        let mut out = Vec::new();
        let (mut start, mut used, mut space) = (0, 0, None);
        for (n, g) in line.grapheme_indices(true) {
            let wide = width(g);
            if used + wide >= columns && n > start {
                let cut = space.filter(|s| *s > start).unwrap_or(n);
                out.push((start, cut));
                (start, used, space) = (cut, width(slice(line, cut, n)), None);
            }
            used += wide;
            if g == " " {
                space = Some(n + 1);
            }
        }
        out.push((start, line.len()));
        out
    }

    fn pieces_of(&self, line: usize) -> Vec<(usize, usize)> {
        Self::pieces(
            self.lines.get(line).map(String::as_str).unwrap_or_default(),
            self.columns,
        )
    }

    /// Whether a line is shown as one, not broken.
    fn is_whole(&self, line: usize) -> bool {
        self.pieces_of(line).len() < 2
    }

    /// Which piece of its line a place is in, and its column there.
    fn shown_at(&self, at: At) -> (usize, usize) {
        let line = self.lines.get(at.line).map(String::as_str).unwrap_or_default();
        let pieces = self.pieces_of(at.line);
        let here = pieces.iter().rposition(|(start, _)| *start <= at.byte).unwrap_or(0);
        (here, width(slice(line, pieces.get(here).map_or(0, |p| p.0), at.byte)))
    }

    /// The piece of a line shown under one, or over it, if there is one.
    fn shown_beside(&self, line: usize, piece: usize, down: bool) -> Option<(usize, usize)> {
        if down {
            if piece + 1 < self.pieces_of(line).len() {
                Some((line, piece + 1))
            } else {
                (line + 1 < self.lines.len()).then_some((line + 1, 0))
            }
        } else if piece > 0 {
            Some((line, piece - 1))
        } else {
            Some((line.checked_sub(1)?, usize::MAX))
        }
    }

    /// Up or down by so many lines as they're shown.
    fn vertical(&self, down: bool, by: usize) -> At {
        let mut at = self.at;
        for _ in 0..by {
            let (piece, column) = self.shown_at(at);
            at = match self.shown_beside(at.line, piece, down) {
                Some((line, piece)) => self.in_piece(line, piece, column),
                None if down => return self.end(),
                None => return At::default(),
            };
        }
        at
    }

    /// The place nearest a column of one piece of a line.
    fn in_piece(&self, line: usize, piece: usize, column: usize) -> At {
        let text = self.lines.get(line).map(String::as_str).unwrap_or_default();
        let pieces = Self::pieces(text, self.columns);
        let piece = piece.min(pieces.len().saturating_sub(1));
        let (start, end) = pieces.get(piece).copied().unwrap_or_default();
        let shown = slice(text, start, end);
        let mut byte = start;
        for (at, g) in columns_of(shown) {
            if at + width(g) > column {
                break;
            }
            byte += g.len();
        }
        // The end of a broken line is where the next one starts: stay on this one.
        if byte == end && piece + 1 < pieces.len() {
            byte = end - shown.graphemes(true).next_back().map_or(0, str::len);
        }
        At { line, byte }
    }

    fn go(&mut self, to: At, selecting: bool) {
        if selecting {
            self.mark.get_or_insert(self.at);
        } else {
            self.mark = None;
        }
        self.at = to;
        self.typing = false;
    }

    pub fn pointed_at(&mut self, line: usize, column: usize) {
        self.moved(|t| t.point(line, column));
    }

    /// Move the cursor by something other than a key: in vim's visual mode, what's chosen goes on to it.
    fn moved(&mut self, by: impl FnOnce(&mut Typed)) {
        let mark = self.mark;
        if let Some(vim) = &mut self.vim {
            vim.forget();
        }
        by(self);
        if matches!(self.mode(), Some(Mode::Visual | Mode::VisualLine)) {
            self.mark = mark;
        }
        self.settle();
    }

    /// Out of vim's insert mode, the cursor is on a character.
    fn settle(&mut self) {
        if self.mode().is_some_and(|m| m != Mode::Insert) {
            self.at = vim::rest(self, self.at);
        }
    }

    fn point(&mut self, line: usize, column: usize) {
        if self.single {
            let to = self.in_piece(0, 0, column);
            return self.go(to, false);
        }
        // `line` counts lines as they're shown.
        let mut left = line;
        for n in 0..self.lines.len() {
            let many = Self::pieces(self.lines.get(n).map(String::as_str).unwrap_or_default(), self.columns).len();
            if left < many {
                let to = self.in_piece(n, left, column);
                return self.go(to, false);
            }
            left -= many;
        }
        self.go(self.end(), false);
    }

    pub fn wheel(&mut self, down: bool) {
        self.moved(|t| t.go(t.vertical(down, 3), false));
    }

    // -- keys ----------------------------------------------------------------------------------

    /// Do what a key does to text. False if it does nothing to it.
    pub fn key(&mut self, key: Key) -> bool {
        match self.vim.take() {
            Some(mut vim) => {
                vim.key(self, key);
                self.vim = Some(vim);
                true
            }
            None => self.edit(key),
        }
    }

    /// What a key does without vim's keys.
    fn edit(&mut self, key: Key) -> bool {
        let (line, here) = (self.at.line, self.at);
        let start = At { line, byte: 0 };
        let end = At {
            line,
            byte: self.current().len(),
        };
        // Shift with a key that moves selects as it goes.
        let Key(held, code) = key;
        let selecting = held.shift;
        match Key(Modifiers { shift: false, ..held }, code) {
            Key::LEFT => self.go(self.left(), selecting),
            Key::RIGHT => self.go(self.right(), selecting),
            Key(Modifiers::CTRL, Code::Left)
            | Key(Modifiers::ALT, Code::Left)
            | Key(Modifiers::ALT, Code::Char('b')) => self.go(self.word_left(), selecting),
            Key(Modifiers::CTRL, Code::Right)
            | Key(Modifiers::ALT, Code::Right)
            | Key(Modifiers::ALT, Code::Char('f')) => self.go(self.word_right(), selecting),
            Key::HOME | Key(Modifiers::CTRL, Code::Char('a')) => self.go(start, selecting),
            Key::END | Key(Modifiers::CTRL, Code::Char('e')) => self.go(end, selecting),
            Key::UP if !self.single => self.go(self.vertical(false, 1), selecting),
            Key::DOWN if !self.single => self.go(self.vertical(true, 1), selecting),
            Key::PAGE_UP if !self.single => self.go(self.vertical(false, self.page), selecting),
            Key::PAGE_DOWN if !self.single => self.go(self.vertical(true, self.page), selecting),
            Key(Modifiers::CTRL, Code::Home) => self.go(At::default(), selecting),
            Key(Modifiers::CTRL, Code::End) => self.go(self.end(), selecting),
            Key::BACKSPACE | Key(Modifiers::CTRL, Code::Char('h')) => self.remove(self.left()),
            Key::DELETE | Key(Modifiers::CTRL, Code::Char('d')) => self.remove(self.right()),
            Key(Modifiers::CTRL, Code::Char('w'))
            | Key(Modifiers::ALT, Code::Backspace)
            | Key(Modifiers::CTRL, Code::Backspace) => self.remove(self.word_left()),
            Key(Modifiers::CTRL, Code::Char('f'))
            | Key(Modifiers::ALT, Code::Char('d'))
            | Key(Modifiers::CTRL, Code::Delete) => self.remove(self.word_right()),
            Key(Modifiers::CTRL, Code::Char('u')) => self.remove(start),
            Key(Modifiers::CTRL, Code::Char('k')) => self.remove(if here == end { self.right() } else { end }),
            Key(Modifiers::CTRL, Code::Char('z')) => self.travel(true),
            Key(Modifiers::CTRL, Code::Char('y')) => self.travel(false),
            Key(Modifiers::NONE, Code::F(7)) => {
                self.go(At::default(), false);
                self.go(self.end(), true);
            }
            Key(Modifiers::CTRL, Code::Char('c')) => {
                if let Some(mark) = self.mark {
                    self.copied = Copied {
                        text: self.clone().cut(mark, here),
                        lines: false,
                    };
                }
            }
            Key(Modifiers::CTRL, Code::Char('x')) => {
                self.remember(false);
                if let Some(text) = self.cut_selection() {
                    self.copied = Copied { text, lines: false };
                }
            }
            Key(Modifiers::CTRL, Code::Char('v')) => {
                let text = self.copied.text.clone();
                self.insert(&text);
                self.typing = false;
            }
            Key::ENTER if !self.single => self.insert("\n"),
            Key::TAB if !self.single && !selecting => self.insert(TAB),
            _ => match key.typed() {
                Some(c) => self.insert(c.encode_utf8(&mut [0; 4])),
                None => return false,
            },
        }
        true
    }

    // -- drawing -------------------------------------------------------------------------------

    /// Where a line's columns `from..to` are chosen, if any are.
    fn chosen(&self, line: usize, start: usize, end: usize) -> Option<(usize, usize)> {
        let (first, last) = self.span()?;
        let from = if first.line < line { 0 } else { first.byte };
        let to = if last.line > line { usize::MAX } else { last.byte };
        ((first.line..=last.line).contains(&line) && from < end.max(start + 1) && to > start)
            .then_some((from.max(start), to.min(end)))
    }

    /// What's shown as chosen: the selection, or in vim's other modes than insert, the character the cursor's
    /// on, and what visual mode takes in.
    fn span(&self) -> Option<(At, At)> {
        let ends = |mark: At| (mark.min(self.at), mark.max(self.at));
        match self.mode() {
            Some(Mode::Normal) => Some((self.at, vim::after(self, self.at))),
            Some(Mode::Visual) => {
                let (first, last) = ends(self.mark?);
                Some((first, vim::after(self, last)))
            }
            Some(Mode::VisualLine) => {
                let (first, last) = ends(self.mark?);
                let end = self.lines.get(last.line).map_or(0, String::len);
                Some((
                    At {
                        line: first.line,
                        byte: 0,
                    },
                    At {
                        line: last.line,
                        byte: end.max(1),
                    },
                ))
            }
            Some(Mode::Insert) | None => self.mark.map(ends),
        }
    }

    fn draw_piece(
        &self,
        canvas: &mut Canvas<'_>,
        place: Rect,
        line: usize,
        (start, end): (usize, usize),
        style: Drawn,
        focused: bool,
    ) {
        let text = self.lines.get(line).map(String::as_str).unwrap_or_default();
        let chosen = self.chosen(line, start, end).filter(|_| focused);
        // An empty line that's chosen shows it with one cell, as the end of a line does.
        if text.is_empty() && chosen.is_some() && place.width > 0 {
            canvas.text(place.x, place.y, 1, " ", style.bg(canvas.theme.cursor));
        }
        let mut byte = start;
        for (column, g) in columns_of(slice(text, start, end)) {
            let is_chosen = chosen.is_some_and(|(from, to)| (from..to).contains(&byte));
            let style = if is_chosen {
                style.bg(canvas.theme.cursor)
            } else {
                style
            };
            let x = place.x + cells(column);
            if x < place.right() {
                canvas.text(x, place.y, place.right() - x, g, style);
            }
            byte += g.len();
        }
    }

    /// One line, in a place one line high, scrolled sideways to show the cursor.
    pub fn draw_line(&mut self, canvas: &mut Canvas<'_>, area: Rect, id: usize, focused: bool, hint: &str) {
        self.columns = usize::MAX;
        let theme = canvas.theme;
        canvas.fill(area, if focused { theme.background } else { theme.raised });
        let text = self.current().to_owned();
        let inside = Rect {
            x: area.x + 1,
            width: area.width.saturating_sub(2),
            ..area
        };
        let cursor = if focused { width(self.before_cursor()) } else { 0 };
        self.offset = scrolled(self.offset, cursor, usize::from(inside.width), cursor + 1);
        let start = columns_of(&text)
            .take_while(|(at, _)| *at < self.offset)
            .map(|(_, g)| g.len())
            .sum();
        self.draw_piece(
            canvas,
            inside,
            0,
            (start, text.len()),
            Drawn::new().fg(theme.text),
            focused,
        );
        if text.is_empty() {
            canvas.text(inside.x, inside.y, inside.width, hint, theme.faint());
        }
        canvas.hit(
            area,
            Hit::Text {
                field: id,
                line: 0,
                column: self.offset,
            },
        );
        if focused {
            canvas.typing = Some(Position {
                x: inside.x + cells(cursor - self.offset.min(cursor)),
                y: inside.y,
            });
        }
    }

    /// Many lines, broken to fit, with their numbers.
    pub fn draw(&mut self, canvas: &mut Canvas<'_>, area: Rect, id: usize, style: impl Fn(&str, bool) -> Drawn) {
        let theme = canvas.theme;
        // Two digits at least, so that nothing moves as a tenth line comes and goes.
        let margin = cells(self.lines.len().max(10).ilog10() as usize + 3);
        let inside = Rect {
            x: area.x + margin,
            width: area.width.saturating_sub(margin + 1),
            ..area
        };
        self.columns = usize::from(inside.width);
        self.page = usize::from(area.height).saturating_sub(1).max(1);
        let mut shown = Vec::new();
        let mut cursor = (0, 0);
        for (n, line) in self.lines.iter().enumerate() {
            let pieces = Self::pieces(line, self.columns);
            if n == self.at.line {
                let here = pieces
                    .iter()
                    .rposition(|(start, _)| *start <= self.at.byte)
                    .unwrap_or(0);
                let start = pieces.get(here).map_or(0, |p| p.0);
                cursor = (shown.len() + here, width(slice(line, start, self.at.byte)));
            }
            shown.extend(pieces.into_iter().map(|p| (n, p)));
        }
        self.offset = scrolled(self.offset, cursor.0, usize::from(area.height), shown.len());
        let mut fenced = self
            .lines
            .iter()
            .take(shown.get(self.offset).map_or(0, |s| s.0))
            .filter(|l| l.starts_with("```"))
            .count()
            % 2
            == 1;
        for (y, (n, piece)) in (area.y..area.bottom()).zip(shown.iter().skip(self.offset)) {
            let line = self.lines.get(*n).map(String::as_str).unwrap_or_default();
            let here = *n == self.at.line;
            if here {
                canvas.fill(Rect { y, height: 1, ..area }, theme.raised);
            }
            if piece.0 == 0 {
                let color = if here { theme.text } else { theme.dim };
                canvas.text(
                    area.x,
                    y,
                    margin,
                    &format!("{:>1$} ", n + 1, usize::from(margin) - 2),
                    Drawn::new().fg(color),
                );
                fenced ^= line.starts_with("```");
            }
            self.draw_piece(
                canvas,
                Rect { y, height: 1, ..inside },
                *n,
                *piece,
                style(line, fenced),
                true,
            );
        }
        for (k, y) in (area.y..area.bottom()).enumerate() {
            canvas.hit(
                Rect { y, height: 1, ..inside },
                Hit::Text {
                    field: id,
                    line: self.offset + k,
                    column: 0,
                },
            );
        }
        canvas.scroll_bar(area, self.offset, shown.len());
        canvas.typing = Some(Position {
            x: inside.x + cells(cursor.1),
            y: area.y + cells(cursor.0 - self.offset.min(cursor.0)),
        });
    }
}

/// How a line of Markdown is drawn while it's being edited.
pub fn markdown(line: &str, fenced: bool, theme: &super::theme::Theme) -> Drawn {
    let start = line.trim_start();
    if fenced || line.starts_with("```") {
        Drawn::new().fg(theme.green)
    } else if line.starts_with('#') {
        theme.strong(theme.title)
    } else if start.starts_with('>') {
        theme.faint().add_modifier(Modifier::ITALIC)
    } else {
        Drawn::new().fg(theme.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str, keys: &str) -> Typed {
        let mut out = Typed::lines(text);
        out.columns = 10;
        for key in keys.split(' ').filter(|k| !k.is_empty()) {
            assert!(Key::parse(key).is_some_and(|k| out.key(k)), "{key}");
        }
        out
    }

    #[test]
    fn typing_moving_and_taking_out() {
        for (text, keys, after) in [
            ("", "a b enter c", "ab\nc"),
            ("one two", "end ctrl+w", "one "),
            ("one two", "ctrl+right ctrl+w X", "X two"),
            ("one two", "ctrl+k", ""),
            ("one\ntwo", "end ctrl+k", "onetwo"),
            ("one\ntwo", "down backspace", "onetwo"),
            ("one\ntwo", "down end ctrl+u backspace", "one"),
            ("e\u{301}x", "right backspace", "x"),
            ("日本", "end backspace", "日"),
            ("one\ntwo", "shift+down ctrl+x end ctrl+v", "twoone\n"),
            ("one", "shift+end ctrl+c end ctrl+v", "oneone"),
            ("one", "f7 X", "X"),
            ("one", "end a b space c ctrl+z", "one"),
            ("one", "end a b ctrl+z ctrl+y", "oneab"),
            ("a\tb", "delete delete", "b"),
        ] {
            assert_eq!(typed(text, keys).text(), after, "{text:?} {keys}");
        }
    }

    #[test]
    fn up_and_down_go_by_the_lines_shown() {
        // Broken as "one two " "three four" would be in ten columns.
        let text = "one two three four";
        assert_eq!(Typed::pieces(text, 10), [(0, 8), (8, 14), (14, 18)]);
        assert_eq!(typed(text, "down").at().byte, 8);
        assert_eq!(typed(text, "down down down").at().byte, 18);
        assert_eq!(typed(text, "end up").at().byte, 12);
    }

    #[test]
    fn a_line_stays_one() {
        let mut line = Typed::line("a");
        line.insert("b\nc");
        assert!(!line.key(Key::ENTER) && !line.key(Key::UP));
        assert_eq!(line.text(), "ab c");
        line.complete(1, "done ");
        assert_eq!(line.text(), "ab done ");
    }
}
