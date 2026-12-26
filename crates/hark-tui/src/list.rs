//! A list of rows, each made only when it's drawn: a plan of tens of thousands of items has as many, and a
//! screen shows fifty.

use ratatui::layout::Rect;

use super::{
    canvas::{Canvas, Hit, cells, scrolled},
    keys::Key,
    theme::Behind,
};
use hark_core::show::style::Line;

/// Where a list is, and what its rows are for. The cursor stays on the same one when the rows are others,
/// so that a change doesn't lose your place.
#[derive(Debug, Clone)]
pub struct List<K> {
    keys: Vec<K>,
    cursor: usize,
    offset: usize,
    /// Rows last drawn, for a page.
    height: usize,
}

impl<K> Default for List<K> {
    fn default() -> List<K> {
        List {
            keys: Vec::new(),
            cursor: 0,
            offset: 0,
            height: 1,
        }
    }
}

impl<K: PartialEq + Clone> List<K> {
    pub fn of(keys: Vec<K>) -> List<K> {
        List {
            keys,
            ..List::default()
        }
    }

    pub fn set(&mut self, keys: Vec<K>) {
        let place = self.chosen().and_then(|had| keys.iter().position(|k| k == had));
        // If what it was on is gone, what took its place is nearer than the top.
        self.cursor = place.unwrap_or(self.cursor.min(keys.len().saturating_sub(1)));
        self.keys = keys;
    }

    /// The same, where some keys are only there for context: if what it was on is gone, it goes to the next after it
    /// that's one of the `wanted`, or else to the last before.
    pub fn set_wanted(&mut self, keys: Vec<K>, wanted: impl Fn(&K) -> bool) {
        let is_there = |k: &&K| wanted(k) && keys.contains(k);
        let (before, after) = self.keys.split_at(self.cursor.min(self.keys.len()));
        let near = after
            .iter()
            .find(is_there)
            .or_else(|| before.iter().rev().find(is_there));
        let near = near
            .filter(|_| self.chosen().is_some_and(|had| !keys.contains(had)))
            .cloned();
        self.set(keys);
        near.iter().for_each(|k| self.choose(k));
    }

    pub fn keys(&self) -> &[K] {
        &self.keys
    }

    /// The rows last drawn.
    pub fn visible(&self) -> impl Iterator<Item = &K> {
        self.keys.iter().skip(self.offset).take(self.height)
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn chosen(&self) -> Option<&K> {
        self.keys.get(self.cursor)
    }

    pub fn go_to(&mut self, row: usize) {
        self.cursor = row.min(self.keys.len().saturating_sub(1));
    }

    pub fn choose(&mut self, key: &K) {
        if let Some(row) = self.keys.iter().position(|k| k == key) {
            self.cursor = row;
        }
    }

    /// Move by a key that moves in a list. Whether it was one.
    pub fn moved(&mut self, key: Key) -> bool {
        let page = self.height.saturating_sub(1).max(1);
        let to = match key {
            Key::UP => self.cursor.saturating_sub(1),
            Key::DOWN => self.cursor + 1,
            Key::PAGE_UP => self.cursor.saturating_sub(page),
            Key::PAGE_DOWN => self.cursor + page,
            Key::HOME => 0,
            Key::END => usize::MAX,
            _ => return false,
        };
        self.go_to(to);
        true
    }

    /// Up or down by one, round from one end to the other.
    pub fn round(&mut self, down: bool) {
        let many = self.keys.len().max(1);
        self.cursor = (self.cursor + if down { 1 } else { many - 1 }) % many;
    }

    pub fn wheel(&mut self, down: bool) {
        self.go_to(if down {
            self.cursor + 3
        } else {
            self.cursor.saturating_sub(3)
        });
    }

    /// Choose the row that was clicked. Whether it already was, which is as good as enter.
    pub fn clicked(&mut self, row: usize) -> bool {
        let already = row == self.cursor;
        self.go_to(row);
        already
    }

    /// Draw the rows that fit. `row` makes one, given which it is, its key and the columns there are.
    pub fn draw(
        &mut self,
        canvas: &mut Canvas<'_>,
        area: Rect,
        id: usize,
        focused: bool,
        row: impl Fn(usize, &K, usize) -> Line,
    ) {
        self.height = usize::from(area.height);
        self.offset = scrolled(self.offset, self.cursor, self.height, self.keys.len());
        let more = self.keys.len() > self.height;
        let width = area.width.saturating_sub(if more { 2 } else { 0 });
        for ((n, key), y) in self
            .keys
            .iter()
            .enumerate()
            .skip(self.offset)
            .zip(area.y..area.bottom())
        {
            let here = Rect {
                x: area.x,
                y,
                width,
                height: 1,
            };
            if focused && n == self.cursor {
                canvas.fill(here, Behind::Cursor);
            }
            canvas.line(area.x, y, width, row(n, key, width.into()));
            canvas.hit(
                here,
                Hit::Row {
                    list: id,
                    row: n,
                    column: 0,
                },
            );
        }
        canvas.scroll_bar(area, self.offset, self.keys.len());
    }
}

/// Some lists one above another, each under a heading, that scroll as one. Tab goes from one to the next.
#[derive(Debug, Default)]
pub struct Sections<K> {
    pub parts: Vec<Section<K>>,
    pub focus: usize,
    offset: usize,
}

#[derive(Debug)]
pub struct Section<K> {
    pub title: &'static str,
    /// Said after the title, such as that more is on its way.
    pub note: Line,
    pub list: List<K>,
    /// Lines that aren't a list's, if that's what it has.
    pub text: Option<Vec<Line>>,
    /// Whether to say how many there are.
    pub counted: bool,
    /// Rows shown before it scrolls by itself.
    pub most: usize,
    /// Left out while it's empty: what most never have any of.
    pub rare: bool,
}

impl<K: PartialEq + Clone> Section<K> {
    pub fn new(title: &'static str, counted: bool, most: usize) -> Section<K> {
        Section {
            title,
            note: Line::default(),
            list: List::default(),
            text: None,
            counted,
            most,
            rare: false,
        }
    }

    pub fn rare(self) -> Section<K> {
        Section { rare: true, ..self }
    }

    fn is_left_out(&self) -> bool {
        self.rare && self.text.is_none() && self.list.is_empty()
    }

    pub fn text(title: &'static str) -> Section<K> {
        Section {
            text: Some(vec![Line::dim("…")]),
            ..Section::new(title, false, usize::MAX)
        }
    }
}

impl<K: PartialEq + Clone> Sections<K> {
    pub fn of(parts: Vec<Section<K>>) -> Sections<K> {
        Sections {
            parts,
            focus: 0,
            offset: 0,
        }
    }

    pub fn set(&mut self, part: usize, keys: Vec<K>) {
        if let Some(part) = self.parts.get_mut(part) {
            part.list.set(keys);
        }
    }

    pub fn keys_of(&self, part: usize) -> &[K] {
        self.parts.get(part).map(|p| p.list.keys()).unwrap_or_default()
    }

    pub fn list(&mut self) -> Option<&mut List<K>> {
        self.parts.get_mut(self.focus).map(|p| &mut p.list)
    }

    /// Where the keyboard is; failing that, the first row there is.
    pub fn chosen(&self) -> Option<&K> {
        let here = self.parts.get(self.focus).and_then(|p| p.list.chosen());
        here.or_else(|| self.parts.iter().find_map(|p| p.list.chosen()))
    }

    /// To the first list with anything in it, if the one it's on has nothing.
    pub fn settle(&mut self) {
        if self.parts.get(self.focus).is_none_or(|p| p.list.is_empty())
            && let Some(first) = self.parts.iter().position(|p| !p.list.is_empty())
        {
            self.focus = first;
        }
    }

    /// To the next list with anything in it, or the last. False at the end, where focus goes elsewhere.
    pub fn next(&mut self, forward: bool) -> bool {
        let full = |(n, p): (usize, &Section<K>)| (!p.list.is_empty()).then_some(n);
        let parts = self.parts.iter().enumerate();
        let to = if forward {
            parts.skip(self.focus + 1).find_map(full)
        } else {
            parts.take(self.focus).rev().find_map(full)
        };
        self.focus = to.unwrap_or(self.focus);
        to.is_some()
    }

    /// To wherever this is now, if the list that the keyboard is in no longer has it.
    pub fn follow(&mut self, key: &K) {
        let has = |p: &Section<K>| p.list.keys().contains(key);
        if !self.parts.get(self.focus).is_some_and(has)
            && let Some(at) = self.parts.iter().position(has)
        {
            self.focus = at;
            self.list().into_iter().for_each(|l| l.choose(key));
        }
    }

    pub fn first(&mut self, forward: bool) -> bool {
        let full = |(n, p): (usize, &Section<K>)| (!p.list.is_empty()).then_some(n);
        let parts = self.parts.iter().enumerate();
        let to = if forward {
            { parts }.find_map(full)
        } else {
            parts.rev().find_map(full)
        };
        self.focus = to.unwrap_or(self.focus);
        to.is_some()
    }

    pub fn scroll(&mut self, down: bool) {
        self.offset = if down {
            self.offset + 3
        } else {
            self.offset.saturating_sub(3)
        };
    }

    /// Draw them from `first`, the name of the first list. `keep` the cursor in sight, as after a key.
    pub fn draw(
        &mut self,
        canvas: &mut Canvas<'_>,
        area: Rect,
        first: usize,
        focused: bool,
        row: impl Fn(usize, &K, usize) -> Line,
    ) {
        // Where each part begins, if all of them were drawn on one long page.
        let wide = usize::from(area.width.saturating_sub(2));
        let mut places = Vec::new();
        let mut at = 0;
        for part in &self.parts {
            if part.is_left_out() {
                places.push((at, 0, None));
                continue;
            }
            let wrapped = part
                .text
                .as_ref()
                .map(|lines| lines.iter().cloned().flat_map(|l| l.wrapped(wide)).collect::<Vec<_>>());
            // An empty list says so, as an empty text does, rather than leave its heading over nothing.
            let height = wrapped.as_ref().map_or(part.list.len().min(part.most).max(1), Vec::len);
            places.push((at, height, wrapped));
            at += height + 2;
        }
        let height = usize::from(area.height);
        let at = at.saturating_sub(1); // but for the blank line after the last
        let page = at > height;
        if let (Some((top, rows, _)), Some(part)) = (places.get(self.focus), self.parts.get(self.focus))
            && focused
            && !part.list.is_empty()
        {
            let row = scrolled(part.list.offset, part.list.cursor, *rows, part.list.len());
            let cursor = top + 1 + part.list.cursor.saturating_sub(row);
            // With its heading, if the cursor is at the top.
            self.offset = scrolled(self.offset, cursor, height, at);
            if part.list.cursor == 0 {
                self.offset = self.offset.min(*top);
            }
        }
        self.offset = self.offset.min(at.saturating_sub(height));
        let offset = self.offset;
        let y_of = |line: usize| {
            line.checked_sub(offset)
                .filter(|y| *y < height)
                .map(|y| area.y + cells(y))
        };
        for (n, (part, (top, rows, wrapped))) in self.parts.iter_mut().zip(places).enumerate() {
            if part.is_left_out() {
                continue;
            }
            if let Some(y) = y_of(top) {
                let title = if part.counted {
                    format!("{} ({})", part.title, part.list.len())
                } else {
                    part.title.to_owned()
                };
                let over = Rect {
                    x: area.x + 1,
                    y,
                    width: area.width.saturating_sub(1),
                    height: 1,
                };
                let used = canvas.heading(over, &title, focused && n == self.focus);
                canvas.line(
                    area.x + used + 3,
                    y,
                    area.width.saturating_sub(used + if page { 5 } else { 3 }),
                    part.note.clone(),
                );
            }
            if let Some(lines) = wrapped {
                for (k, line) in lines.into_iter().enumerate() {
                    if let Some(y) = y_of(top + 1 + k) {
                        canvas.line(area.x + 1, y, area.width.saturating_sub(1), line);
                    }
                }
                continue;
            }
            if part.list.is_empty() {
                if let Some(y) = y_of(top + 1) {
                    canvas.line(area.x + 1, y, area.width.saturating_sub(1), Line::dim("none"));
                }
                continue;
            }
            part.list.height = rows;
            part.list.offset = scrolled(part.list.offset, part.list.cursor, rows, part.list.len());
            let more = part.list.len() > rows;
            let width = area
                .width
                .saturating_sub(if page { 2 } else { 0 } + if more { 2 } else { 0 });
            for (k, (at, key)) in part
                .list
                .keys
                .iter()
                .enumerate()
                .skip(part.list.offset)
                .take(rows)
                .enumerate()
            {
                let Some(y) = y_of(top + 1 + k) else { continue };
                let here = Rect {
                    x: area.x,
                    y,
                    width,
                    height: 1,
                };
                if focused && n == self.focus && at == part.list.cursor {
                    canvas.fill(here, Behind::Cursor);
                }
                canvas.line(
                    area.x + 1,
                    y,
                    width.saturating_sub(1),
                    row(n, key, usize::from(width.saturating_sub(1))),
                );
                canvas.hit(
                    here,
                    Hit::Row {
                        list: first + n,
                        row: at,
                        column: 0,
                    },
                );
            }
            let mut seen = (top + 1..top + 1 + rows).filter_map(y_of);
            if let (true, Some(y)) = (more, seen.next()) {
                let bar = Rect {
                    x: area.x,
                    y,
                    width: area.width.saturating_sub(if page { 2 } else { 0 }),
                    height: 1 + cells(seen.count()),
                };
                canvas.scroll_bar(bar, part.list.offset, part.list.len());
            }
        }
        canvas.scroll_bar(area, offset, at);
    }
}
