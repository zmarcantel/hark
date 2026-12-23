//! What screens are made of, each drawn in one place so that it's the same on all of them. docs/tui.md says
//! how each looks, and why.

use ratatui::layout::Rect;

use super::{
    canvas::{Canvas, Hit, cells},
    theme::Behind,
};
use hark_core::{show::style::Line, text};

/// One of some choices that are side by side.
pub struct Choice {
    pub word: String,
    pub chosen: bool,
    /// It loses something.
    pub danger: bool,
    /// What a click on it does.
    pub hit: Hit,
}

impl Canvas<'_> {
    /// The raised band over a screen, about the thing as a whole, in at most this many lines. Gives back the
    /// room under it.
    pub fn band(&mut self, area: Rect, lines: impl IntoIterator<Item = Line>, most: u16) -> Rect {
        let wide = area.width.saturating_sub(2);
        let lines: Vec<Line> = lines.into_iter().flat_map(|l| l.wrapped(wide.into())).collect();
        let high = cells(lines.len()).min(most).min(area.height);
        self.fill(Rect { height: high, ..area }, Behind::Raised);
        for (y, line) in (area.y..area.y + high).zip(lines) {
            self.line_with_links(area.x + 1, y, wide, line);
        }
        Rect {
            y: area.y + high,
            height: area.height - high,
            ..area
        }
    }

    /// A heading over a list or a text, on the first line of its area. Gives back how wide it is.
    pub fn heading(&mut self, area: Rect, said: &str, focused: bool) -> u16 {
        self.text(area.x, area.y, area.width, said, self.theme.heading(focused))
    }

    /// A field's name, before the field.
    pub fn label(&mut self, x: u16, y: u16, width: u16, name: &str, focused: bool) {
        self.text(x, y, width, name, self.theme.label(focused));
    }

    /// Some choices side by side, in a form's field or as a question's answers. Gives back where they end.
    pub fn choices(&mut self, place: Rect, focused: bool, choices: impl IntoIterator<Item = Choice>) -> u16 {
        let mut x = place.x;
        for Choice {
            word,
            chosen,
            danger,
            hit,
        } in choices
        {
            let style = self.theme.choice(chosen, focused, danger);
            let room = place.right().saturating_sub(x);
            let width = self.text(x, place.y, room, &format!(" {word} "), style);
            let spot = Rect {
                x,
                y: place.y,
                width,
                height: 1,
            };
            self.hit(spot, hit);
            x += width + 1;
        }
        x
    }

    /// What a dialog asks, at the top of it. Gives back how many lines it took, with a blank one after it.
    pub fn question(&mut self, dialog: Rect, said: &str) -> u16 {
        let mut used = 0;
        for line in said.lines() {
            let rest = Rect {
                y: dialog.y + used,
                height: dialog.height.saturating_sub(used),
                ..dialog
            };
            let took = self.paragraph(rest, Line::plain(line), self.theme.bold());
            used += took.max(u16::from(rest.height > 0));
        }
        used + 1
    }

    /// Which keys do what, on the last line of a dialog. Where there isn't room for all of them, what enter and
    /// escape do is left till last.
    pub fn keys(&mut self, dialog: Rect, said: &str) {
        let y = dialog.bottom().saturating_sub(1);
        let mut parts: Vec<&str> = said.split(" · ").collect();
        while parts.len() > 1 && text::width(&parts.join(" · ")) > usize::from(dialog.width) {
            let spare = |p: &&str| !p.starts_with("enter") && !p.starts_with("escape");
            parts.remove(parts.iter().position(spare).unwrap_or(0));
        }
        self.text(dialog.x, y, dialog.width, &parts.join(" · "), self.theme.faint());
    }

    /// A list with nothing in it says so, where its first row would be. Gives back how many lines it took.
    pub fn nothing(&mut self, area: Rect, said: &str) -> u16 {
        self.paragraph(area, Line::dim(said), self.theme.text())
    }
}
