//! Drawing: text in its place, boxes, scroll bars, and what a click on each place does.

use ratatui::{
    buffer::Buffer,
    layout::{Position, Rect},
    style::{Color, Style as Drawn},
};
use unicode_segmentation::UnicodeSegmentation;

use super::{keys::Key, theme::Theme};
use hark_core::{format::characters::harmless, format::item::Kind, keys::Action, show::style::Line, text};

/// What a click does. Each is found again by the screen that drew it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hit {
    /// As if this key had been pressed.
    Key(Key),
    Do(Action),
    /// A row of the list that the screen calls this.
    Row {
        list: usize,
        row: usize,
        column: usize,
    },
    Link(String),
    /// An item, by its id.
    Item(String),
    /// A commit, by its hash.
    Commit(String),
    /// One of an item's kinds, chosen.
    Kind(Kind),
    /// A label from a group, or none from it, chosen.
    Pick {
        group: usize,
        choice: Option<usize>,
    },
    /// A place in text being edited.
    Text {
        field: usize,
        line: usize,
        column: usize,
    },
    Dismiss,
}

/// Where a frame is drawn, and what's where in it.
pub struct Canvas<'b> {
    pub buffer: &'b mut Buffer,
    pub theme: Theme,
    hits: Vec<(Rect, Hit)>,
    /// Where the terminal's own cursor goes: where typing does.
    pub typing: Option<Position>,
}

/// A number of columns or lines, as a place on screen: there are never more than fit in one.
pub fn cells(n: usize) -> u16 {
    u16::try_from(n).unwrap_or(u16::MAX)
}

/// The lines that show a cursor, scrolled no more than it takes.
pub fn scrolled(offset: usize, cursor: usize, height: usize, of: usize) -> usize {
    let offset = offset.min(of.saturating_sub(height));
    if cursor < offset {
        cursor
    } else if height > 0 && cursor >= offset + height {
        cursor + 1 - height
    } else {
        offset
    }
}

impl<'b> Canvas<'b> {
    pub fn new(buffer: &'b mut Buffer, theme: Theme) -> Canvas<'b> {
        let area = buffer.area;
        buffer.reset();
        buffer.set_style(area, theme.plain());
        Canvas {
            buffer,
            theme,
            hits: Vec::new(),
            typing: None,
        }
    }

    pub fn area(&self) -> Rect {
        self.buffer.area
    }

    pub fn into_hits(self) -> (Vec<(Rect, Hit)>, Option<Position>) {
        (self.hits, self.typing)
    }

    pub fn hit(&mut self, area: Rect, hit: Hit) {
        self.hits.push((area.intersection(self.buffer.area), hit));
    }

    /// Nothing drawn so far can be clicked: a dialog is in front of it.
    pub fn cover(&mut self) {
        self.hits.clear();
        self.typing = None;
    }

    pub fn fill(&mut self, area: Rect, color: Color) {
        self.buffer
            .set_style(area.intersection(self.buffer.area), Drawn::new().bg(color));
    }

    pub fn blank(&mut self, area: Rect, color: Color) {
        let style = Drawn::new().fg(self.theme.text).bg(color);
        for place in area.intersection(self.buffer.area).positions() {
            if let Some(cell) = self.buffer.cell_mut(place) {
                cell.reset();
                cell.set_style(style);
            }
        }
    }

    /// Text, from a place to at most this many columns. Gives back how many it took.
    pub fn text(&mut self, x: u16, y: u16, width: u16, said: &str, style: Drawn) -> u16 {
        if !self.buffer.area.contains(Position { x, y }) {
            return 0;
        }
        let (end, _) = self.buffer.set_stringn(x, y, harmless(said), width.into(), style);
        end - x
    }

    /// A line, cut to this many columns, with an ellipsis if anything goes.
    pub fn line(&mut self, x: u16, y: u16, width: u16, line: Line) -> u16 {
        self.line_over(x, y, width, line, Drawn::new())
    }

    /// `line`, with what it doesn't say of how it's drawn taken from `base`.
    pub fn line_over(&mut self, x: u16, y: u16, width: u16, line: Line, base: Drawn) -> u16 {
        let line = line.fit(width.into());
        let mut at = x;
        for (style, said) in line.spans() {
            let room = (x + width).saturating_sub(at);
            at += self.text(at, y, room, said, base.patch(self.theme.drawn(style)));
        }
        at - x
    }

    /// `line`, where each id that's shown as a link opens its item.
    pub fn line_with_links(&mut self, x: u16, y: u16, width: u16, line: Line) {
        let line = line.fit(width.into());
        let mut at = x;
        for (style, said) in line.spans() {
            let wide = cells(text::width(said));
            if style.link {
                let spot = Rect {
                    x: at,
                    y,
                    width: wide,
                    height: 1,
                };
                self.hit(spot, Hit::Item(said.to_owned()));
            }
            at += wide;
        }
        self.line(x, y, width, line);
    }

    /// Lines broken to fit. Gives back how many there were.
    pub fn paragraph(&mut self, area: Rect, line: Line, base: Drawn) -> u16 {
        let lines = line.wrapped(area.width.into());
        let many = cells(lines.len());
        for (y, line) in (area.y..area.bottom()).zip(lines) {
            self.line_over(area.x, y, area.width, line, base);
        }
        many.min(area.height)
    }

    /// A vertical line.
    pub fn divider(&mut self, x: u16, area: Rect) {
        for y in area.y..area.bottom() {
            self.text(x, y, 1, "│", Drawn::new().fg(self.theme.lines));
        }
    }

    /// Where a long list is, at its right edge, when there's more than shows.
    pub fn scroll_bar(&mut self, area: Rect, offset: usize, of: usize) {
        let height = usize::from(area.height);
        if of <= height || area.width == 0 || height == 0 {
            return;
        }
        let size = (height * height / of).max(1);
        let from = offset * (height - size) / (of - height).max(1);
        for (n, y) in (area.y..area.bottom()).enumerate() {
            let color = if (from..from + size).contains(&n) {
                self.theme.dim
            } else {
                self.theme.lines
            };
            self.text(area.right() - 1, y, 1, "▐", Drawn::new().fg(color));
        }
    }

    /// A dialog's box in the middle of the screen, as high as it's asked to be or as there's room for.
    /// Gives back the room inside.
    pub fn dialog(&mut self, width: u16, height: u16, title: &str) -> Rect {
        let all = self.area();
        super::theme::fade(self.buffer, all, &self.theme);
        self.cover();
        let width = width.min(all.width.saturating_sub(2)).max(all.width.min(20));
        let height = (height + 4).min(all.height);
        let area = Rect {
            x: all.x + (all.width - width) / 2,
            y: all.y + (all.height - height) / 2,
            width,
            height,
        };
        let theme = self.theme;
        self.blank(area, theme.raised);
        let edge = Drawn::new().fg(theme.accent);
        let across = "─".repeat(usize::from(width.saturating_sub(2)));
        self.text(area.x, area.y, width, &format!("╭{across}╮"), edge);
        self.text(
            area.x,
            area.bottom().saturating_sub(1),
            width,
            &format!("╰{across}╯"),
            edge,
        );
        for y in area.y + 1..area.bottom().saturating_sub(1) {
            self.text(area.x, y, 1, "│", edge);
            self.text(area.right() - 1, y, 1, "│", edge);
        }
        if !title.is_empty() {
            let said = text::fit(&format!(" {title} "), usize::from(width.saturating_sub(4)));
            self.text(
                area.x + 2,
                area.y,
                width.saturating_sub(4),
                &said,
                theme.strong(theme.accent),
            );
        }
        // A blank line and two columns around what's in it, if there's room for them.
        let (left, top) = (3.min(width / 4), if height >= all.height { 1 } else { 2 });
        Rect {
            x: area.x + left,
            y: area.y + top,
            width: width - 2 * left,
            height: height.saturating_sub(2 * top),
        }
    }
}

/// The column where each character a person sees begins, and where the last one ends.
pub fn columns_of(line: &str) -> impl Iterator<Item = (usize, &str)> {
    line.graphemes(true).scan(0, |at, g| {
        let here = *at;
        *at += text::width(g);
        Some((here, g))
    })
}
