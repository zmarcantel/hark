//! What can be picked as it's typed.

use super::*;

/// Ways to finish what's being typed, each with what it means.
#[derive(Debug, Default)]
pub struct Choices {
    list: List<(String, String)>,
}

impl Choices {
    const MOST: usize = 10;

    pub fn set(&mut self, found: Vec<(String, String)>) {
        self.list = List::of(found);
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn chosen(&self) -> Option<&str> {
        self.list.chosen().map(|(value, _)| value.as_str())
    }

    pub fn height(&self) -> u16 {
        cells(self.list.len().min(Self::MOST))
    }

    /// Up and down, a page at a time or round from one end to the other. Whether the key was one of those.
    pub fn moved(&mut self, key: Key) -> bool {
        let moves = matches!(key, Key::UP | Key::DOWN) && !self.is_empty();
        if moves {
            self.list.round(key == Key::DOWN);
        }
        moves || matches!(key, Key::PAGE_UP | Key::PAGE_DOWN) && !self.is_empty() && self.list.moved(key)
    }

    pub fn clicked(&mut self, row: usize) {
        self.list.go_to(row);
    }

    pub fn draw(&mut self, canvas: &mut Canvas<'_>, area: Rect, id: usize) {
        self.list.draw(canvas, area, id, true, |_, (value, about), _| {
            let line = Line::plain(format!(" {value}"));
            if about.is_empty() {
                line
            } else {
                line.with(Style::DIM, format!("   {about}"))
            }
        });
    }
}
