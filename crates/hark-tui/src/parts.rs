//! What screens are made of, each drawn in one place so that it's the same on all of them. docs/tui.md says
//! how each looks, and why.

use ratatui::layout::Rect;

use super::{
    canvas::{Canvas, Hit, cells},
    theme::Behind,
};
use hark_core::show::style::Line;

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

    /// A field's choices, side by side: what each says, whether it's chosen, and what a click on it does.
    /// Gives back where they end.
    pub fn choices(
        &mut self,
        place: Rect,
        focused: bool,
        choices: impl IntoIterator<Item = (String, bool, Hit)>,
    ) -> u16 {
        let mut x = place.x + 1;
        for (word, chosen, hit) in choices {
            let style = self.theme.choice(chosen, focused);
            x += self.pressed(x, place, &word, style, hit) + 1;
        }
        x
    }

    /// A dialog's buttons, side by side: what each says, whether enter presses it, whether it's dangerous, and
    /// what a click on it does. Gives back where they end.
    pub fn buttons(&mut self, place: Rect, buttons: impl IntoIterator<Item = (&'static str, bool, bool, Hit)>) -> u16 {
        let mut x = place.x;
        for (word, chosen, danger, hit) in buttons {
            let style = self.theme.button(chosen, danger);
            x += self.pressed(x, place, word, style, hit) + 2;
        }
        x
    }

    fn pressed(&mut self, x: u16, place: Rect, word: &str, style: super::theme::Drawn, hit: Hit) -> u16 {
        let room = place.right().saturating_sub(x);
        let width = self.text(x, place.y, room, &format!(" {word} "), style);
        let spot = Rect {
            x,
            y: place.y,
            width,
            height: 1,
        };
        self.hit(spot, hit);
        width
    }

    /// Which keys do what, on the last line of a dialog.
    pub fn keys(&mut self, dialog: Rect, said: &str) {
        let y = dialog.bottom().saturating_sub(1);
        self.text(dialog.x, y, dialog.width, said, self.theme.faint());
    }

    /// A list with nothing in it says so, where its first row would be.
    pub fn nothing(&mut self, area: Rect, said: &str) {
        self.paragraph(area, Line::dim(said), self.theme.text());
    }
}
