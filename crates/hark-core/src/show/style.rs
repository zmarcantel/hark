//! Text with colours, as both the command line and the terminal UI show it.

use crate::format::characters::harmless;
use crate::text;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Color {
    Red,
    Green,
    Yellow,
    /// The command line has no orange, and says yellow.
    Orange,
    /// Nor two purples: it says magenta.
    Purple,
    Blue,
    Magenta,
    Cyan,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Style {
    pub color: Option<Color>,
    pub bold: bool,
    pub dim: bool,
    pub strike: bool,
    /// It leads somewhere, if it's in the terminal UI.
    pub link: bool,
}

impl Style {
    pub const PLAIN: Style = Style {
        color: None,
        bold: false,
        dim: false,
        strike: false,
        link: false,
    };
    pub const BOLD: Style = Style {
        bold: true,
        ..Style::PLAIN
    };
    pub const DIM: Style = Style {
        dim: true,
        ..Style::PLAIN
    };
    /// Over a column of a list, or a day in a chart.
    pub const COLUMN: Style = Style {
        bold: true,
        ..Style::DIM
    };

    // By what they mean, so that a meaning looks the same everywhere: docs/tui.md says which is which. Nothing
    // else names a colour.

    /// Where you are, or what's chosen.
    pub const CHOSEN: Style = Style::bold(Color::Orange);
    /// For anything that isn't ideal: work over its estimate, a date at risk or past, a mistake.
    pub const WRONG: Style = Style::bold(Color::Red);
    /// What can't go on: it's blocked, or was refused.
    pub const STOPPED: Style = Style::color(Color::Red);
    /// Look at this, though nothing's wrong.
    pub const WARNING: Style = Style::color(Color::Yellow);
    pub const GOOD: Style = Style::color(Color::Green);
    /// An item that's in progress.
    pub const UNDER_WAY: Style = Style::color(Color::Green);
    pub const DROPPED: Style = Style {
        strike: true,
        ..Style::DIM
    };
    /// An item that can start.
    pub const READY: Style = Style::color(Color::Cyan);
    /// The mark that turns while hark works something out.
    pub const BUSY: Style = Style::color(Color::Cyan);
    /// The day something is due, in a chart.
    pub const DUE: Style = Style::color(Color::Cyan);
    pub const PERSON: Style = Style::color(Color::Blue);
    pub const DECISION: Style = Style::color(Color::Magenta);
    /// The longest chain of work: a colour that can't be taken for red, which means trouble.
    pub const CHAIN: Style = Style::bold(Color::Purple);
    /// Files and lines in a commit.
    pub const ADDED: Style = Style::color(Color::Green);
    pub const REMOVED: Style = Style::color(Color::Red);
    pub const CHANGED: Style = Style::color(Color::Yellow);

    #[must_use]
    pub const fn strong(self) -> Style {
        Style { bold: true, ..self }
    }

    #[must_use]
    pub const fn linked(self) -> Style {
        Style { link: true, ..self }
    }

    const fn color(color: Color) -> Style {
        Style {
            color: Some(color),
            ..Style::PLAIN
        }
    }

    const fn bold(color: Color) -> Style {
        Style {
            bold: true,
            ..Style::color(color)
        }
    }
}

/// One line of styled text. Nothing in it can tell the terminal anything: see `harmless`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Line(Vec<(Style, String)>);

impl Line {
    pub fn plain(text: impl AsRef<str>) -> Line {
        Line::styled(Style::PLAIN, text)
    }

    pub fn styled(style: Style, text: impl AsRef<str>) -> Line {
        Line::default().with(style, text)
    }

    pub fn dim(text: impl AsRef<str>) -> Line {
        Line::styled(Style::DIM, text)
    }

    /// Work that's going on: a mark that turns, and what's being done.
    pub fn busy(turning: &str, doing: &str) -> Line {
        Line::styled(Style::BUSY, turning).with(Style::DIM, format!(" {doing}"))
    }

    pub fn push(&mut self, style: Style, text: impl AsRef<str>) {
        // A line is one line, whatever it's told to hold.
        let text = harmless(text.as_ref()).replace(['\n', '\t'], " ");
        match self.0.last_mut() {
            _ if text.is_empty() => {}
            Some((last, held)) if *last == style => held.push_str(&text),
            _ => self.0.push((style, text)),
        }
    }

    #[must_use]
    pub fn with(mut self, style: Style, text: impl AsRef<str>) -> Line {
        self.push(style, text);
        self
    }

    /// More text in no style of its own.
    #[must_use]
    pub fn and(self, text: impl AsRef<str>) -> Line {
        self.with(Style::PLAIN, text)
    }

    /// The same, with where it first says this shown to lead somewhere.
    #[must_use]
    pub fn linked(self, said: impl AsRef<str>) -> Line {
        let (mut out, mut done) = (Line::default(), false);
        for (style, text) in self.0 {
            match text.split_once(said.as_ref()).filter(|_| !done) {
                Some((before, after)) => {
                    done = true;
                    out.push(style, before);
                    out.push(style.linked(), said.as_ref());
                    out.push(style, after);
                }
                None => out.push(style, text),
            }
        }
        out
    }

    pub fn extend(&mut self, more: Line) {
        more.0.into_iter().for_each(|(style, text)| self.push(style, text));
    }

    #[must_use]
    pub fn join(mut self, more: Line) -> Line {
        self.extend(more);
        self
    }

    pub fn spans(&self) -> impl Iterator<Item = (Style, &str)> {
        self.0.iter().map(|(style, text)| (*style, text.as_str()))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn text(&self) -> String {
        self.0.iter().map(|(_, text)| text.as_str()).collect()
    }

    /// Columns it takes.
    pub fn width(&self) -> usize {
        self.0.iter().map(|(_, text)| text::width(text)).sum()
    }

    /// Cut to this many columns, with an ellipsis if anything goes.
    #[must_use]
    pub fn fit(self, columns: usize) -> Line {
        if self.width() <= columns {
            return self;
        }
        let mut out = Line::default();
        let mut room = columns;
        for (style, text) in self.0 {
            let width = text::width(&text);
            if width < room {
                room -= width;
                out.push(style, text);
            } else {
                // Room for the ellipsis is always kept, so there's a column for it here.
                out.push(style, text::fit(&format!("{text}\u{2026}"), room));
                break;
            }
        }
        out
    }

    /// Exactly this many columns: cut, or filled out with spaces.
    #[must_use]
    pub fn pad(self, columns: usize) -> Line {
        let line = self.fit(columns);
        let short = columns.saturating_sub(line.width());
        line.and(" ".repeat(short))
    }

    /// The same, with what follows the first row further in than it, so that nothing a title says starts a row
    /// as a message does.
    pub fn hung(self, columns: usize) -> Vec<Line> {
        let text = self.text();
        let within = (text.len() - text.trim_start_matches(' ').len() + 4).min(columns / 2);
        if self.width() <= columns || within == 0 {
            return self.wrapped(columns);
        }
        let mut rows = self.broken(columns, columns - within).into_iter();
        let first = rows.next().unwrap_or_default();
        let rest = rows.map(|row| Line::plain(" ".repeat(within)).join(row));
        std::iter::once(first).chain(rest).collect()
    }

    /// Broken between words to fit this many columns.
    pub fn wrapped(self, columns: usize) -> Vec<Line> {
        self.broken(columns, columns)
    }

    /// `rest`: the columns that rows after the first may take.
    fn broken(self, first: usize, rest: usize) -> Vec<Line> {
        let mut columns = first;
        if self.width() <= columns || columns == 0 {
            return vec![self];
        }
        let mut lines = vec![Line::default()];
        let mut used = 0;
        for (style, text) in &self.0 {
            for piece in text.split_inclusive(' ') {
                let word = text::width(piece.trim_end());
                if used > 0 && used + word > columns {
                    lines.push(Line::default());
                    (used, columns) = (0, rest);
                }
                let mut left = piece;
                // A word longer than a line is broken where it must be.
                while text::width(left.trim_end()) > columns {
                    let cut = fitting(left, columns);
                    if let Some(line) = lines.last_mut() {
                        line.push(*style, text::slice_to(left, cut));
                    }
                    lines.push(Line::default());
                    columns = rest;
                    left = text::slice_from(left, cut);
                }
                used += text::width(left);
                if let Some(line) = lines.last_mut() {
                    line.push(*style, left);
                }
            }
        }
        lines
    }
}

/// How many bytes of a text fit in some columns: a character at least.
fn fitting(text: &str, columns: usize) -> usize {
    let mut used = 0;
    let end = text.char_indices().skip(1).find(|(n, _)| {
        used = text::width(text::slice_to(text, *n));
        let next = text::slice_from(text, *n)
            .chars()
            .next()
            .map_or(0, |c| text::width(c.encode_utf8(&mut [0; 4])));
        used + next > columns
    });
    end.map_or(text.len(), |(n, _)| n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_fit_and_wrap() {
        let line = || Line::plain("one ").with(Style::BOLD, "two three");
        assert_eq!(line().fit(13).text(), "one two three");
        assert_eq!(line().fit(9).text(), "one two \u{2026}");
        assert_eq!(line().fit(4).text(), "one\u{2026}");
        assert_eq!(line().pad(15).width(), 15);
        let wrapped: Vec<String> = line().wrapped(7).iter().map(|l| l.text()).collect();
        assert_eq!(wrapped, ["one two ", "three"]);
        let wrapped: Vec<String> = Line::plain("abcdefgh").wrapped(3).iter().map(|l| l.text()).collect();
        assert_eq!(wrapped, ["abc", "def", "gh"]);
        let hung: Vec<String> = Line::plain("  one two three four")
            .hung(12)
            .iter()
            .map(|l| l.text())
            .collect();
        assert_eq!(hung, ["  one two ", "      three ", "      four"]);
    }

    #[test]
    fn nothing_reaches_the_terminal_but_text() {
        assert_eq!(
            Line::plain("a\u{1b}]0;x\u{7}\u{9b}b\r").text(),
            "a\u{fffd}]0;x\u{fffd}\u{fffd}b\u{fffd}"
        );
    }
}
