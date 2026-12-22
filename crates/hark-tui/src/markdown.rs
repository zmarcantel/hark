//! Markdown, as it's read on screen.

use std::collections::HashMap;

use pulldown_cmark::{Alignment, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use ratatui::{
    layout::Rect,
    style::{Modifier, Style as Drawn},
};
use unicode_segmentation::UnicodeSegmentation;

use super::{
    canvas::{Canvas, Hit},
    keys::Key,
    state::Commits,
    theme::Theme,
};
use hark_core::{
    format::characters::harmless,
    format::docs,
    history::shown,
    text::{slice, width},
};

/// Text drawn one way, and where it leads if it's a link.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Piece {
    text: String,
    style: Drawn,
    link: Option<usize>,
}

#[derive(Debug, Clone, Default)]
struct Shown {
    pieces: Vec<Piece>,
    /// Code, which has a background of its own.
    code: bool,
}

#[derive(Debug, Clone)]
pub struct Heading {
    pub anchor: String,
    pub text: String,
    pub level: usize,
    line: usize,
}

/// A document laid out for some width, and how far it's scrolled.
#[derive(Debug, Clone, Default)]
pub struct Page {
    source: String,
    /// The width, the theme, and how many commits were known when it was laid out.
    made_for: Option<(u16, &'static str, usize)>,
    lines: Vec<Shown>,
    links: Vec<Hit>,
    /// As it's written, and not Markdown.
    plain: bool,
    pub headings: Vec<Heading>,
    offset: usize,
    height: usize,
    /// To go to once it's laid out.
    wanted: Option<String>,
}

impl Page {
    pub fn of(markdown: &str) -> Page {
        let mut page = Page {
            source: markdown.to_owned(),
            ..Page::default()
        };
        page.headings = docs::headings(markdown)
            .into_iter()
            .map(|h| Heading {
                anchor: h.anchor,
                text: h.text,
                level: h.level,
                line: 0,
            })
            .collect();
        page
    }

    /// Other text, in the same place.
    pub fn set(&mut self, markdown: &str) {
        if markdown != self.source {
            *self = Page {
                offset: self.offset,
                height: self.height,
                ..Page::of(markdown)
            };
        }
    }

    /// The same for text that isn't Markdown, such as a commit's message.
    pub fn set_plain(&mut self, text: &str) {
        if text != self.source || !self.plain {
            *self = Page {
                source: text.to_owned(),
                plain: true,
                offset: self.offset,
                height: self.height,
                ..Page::default()
            };
        }
    }

    /// What it says that could be the hash of a commit.
    pub fn hashes(&self) -> impl Iterator<Item = &str> {
        shown::hashes(&self.source)
            .into_iter()
            .map(|r| hark_core::text::slice(&self.source, r.start, r.end))
    }

    /// To a heading, by its anchor. False if there's none.
    pub fn go_to(&mut self, anchor: &str) -> bool {
        let there = self.headings.iter().any(|h| h.anchor == anchor);
        if there {
            self.wanted = Some(anchor.to_owned());
        }
        there
    }

    pub fn moved(&mut self, key: Key) -> bool {
        let page = self.height.saturating_sub(2).max(1);
        self.offset = match key {
            Key::UP => self.offset.saturating_sub(1),
            Key::DOWN => self.offset + 1,
            Key::PAGE_UP => self.offset.saturating_sub(page),
            Key::PAGE_DOWN | Key::SPACE => self.offset + page,
            Key::HOME => 0,
            Key::END => usize::MAX,
            _ => return false,
        };
        self.hold();
        true
    }

    pub fn wheel(&mut self, down: bool) {
        self.offset = if down {
            self.offset + 3
        } else {
            self.offset.saturating_sub(3)
        };
        self.hold();
    }

    fn hold(&mut self) {
        self.offset = self.offset.min(self.lines.len().saturating_sub(self.height));
    }

    /// `commits`: those known, which it links to where it says their hash.
    pub fn draw(&mut self, canvas: &mut Canvas<'_>, area: Rect, commits: &Commits) {
        let theme = canvas.theme;
        let wide = area.width.saturating_sub(2);
        let made_for = Some((wide, theme.name, commits.many()));
        if self.made_for != made_for {
            self.lay_out(usize::from(wide), &theme, commits);
            self.made_for = made_for;
        }
        self.height = usize::from(area.height);
        if let Some(anchor) = self.wanted.take()
            && let Some(heading) = self.headings.iter().find(|h| h.anchor == anchor)
        {
            self.offset = heading.line;
        }
        self.hold();
        for (y, line) in (area.y..area.bottom()).zip(self.lines.iter().skip(self.offset)) {
            if line.code {
                canvas.fill(
                    Rect {
                        x: area.x,
                        y,
                        width: wide,
                        height: 1,
                    },
                    theme.raised,
                );
            }
            let mut x = area.x;
            for piece in &line.pieces {
                let used = canvas.text(x, y, (area.x + wide).saturating_sub(x), &piece.text, piece.style);
                if let Some(hit) = piece.link.and_then(|n| self.links.get(n)) {
                    canvas.hit(
                        Rect {
                            x,
                            y,
                            width: used,
                            height: 1,
                        },
                        hit.clone(),
                    );
                }
                x += used;
            }
        }
        canvas.scroll_bar(area, self.offset, self.lines.len());
    }

    fn lay_out(&mut self, wide: usize, theme: &Theme, commits: &Commits) {
        let mut layout = Layout {
            commits,
            wide,
            theme: *theme,
            lines: Vec::new(),
            links: Vec::new(),
            styles: vec![Drawn::new().fg(theme.text)],
            run: Vec::new(),
            link: None,
            hangs: Vec::new(),
            code: None,
            table: None,
            headings: Vec::new(),
            tight: false,
        };
        let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
        if self.plain {
            for line in self.source.lines() {
                if line.trim().is_empty() {
                    layout.lines.push(Shown::default());
                } else {
                    // What it wraps to is as far in as it is.
                    let line = line.replace('\t', "    ");
                    let said = line.trim_start_matches(' ');
                    let rest = Piece {
                        text: " ".repeat((line.len() - said.len()).min(wide / 2)),
                        style: Drawn::new(),
                        link: None,
                    };
                    layout.hangs.push(Hang {
                        first: None,
                        rest,
                        number: None,
                        is_list: false,
                    });
                    layout.say(said, layout.style());
                    layout.flush();
                    layout.hangs.pop();
                }
            }
            self.lines = layout.lines;
            self.links = layout.links;
            return;
        }
        let mut depth = 0_usize;
        for event in Parser::new_ext(&self.source, options) {
            // What's nested deeper than anyone could read is shown at the last level that counts.
            let shown = match &event {
                Event::Start(Tag::BlockQuote(_) | Tag::List(_) | Tag::Item) => {
                    depth += 1;
                    depth <= DEEPEST
                }
                Event::End(TagEnd::BlockQuote(_) | TagEnd::List(_) | TagEnd::Item) => {
                    depth = depth.saturating_sub(1);
                    depth < DEEPEST
                }
                _ => true,
            };
            if shown {
                layout.event(event);
            }
        }
        layout.flush();
        while layout.lines.last().is_some_and(|l| l.pieces.is_empty()) {
            layout.lines.pop();
        }
        // The two readers of headings agree but on oddities: go by the text.
        let mut from = 0;
        let mut places: HashMap<usize, usize> = HashMap::new();
        for (n, heading) in self.headings.iter().enumerate() {
            let same = |(text, _): &(String, usize)| docs::anchor(text) == docs::anchor(&heading.text);
            if let Some(k) = layout.headings.iter().skip(from).position(same) {
                places.insert(n, layout.headings.get(from + k).map_or(0, |h| h.1));
                from += k + 1;
            }
        }
        for (n, heading) in self.headings.iter_mut().enumerate() {
            heading.line = places.get(&n).copied().unwrap_or(0);
        }
        self.lines = layout.lines;
        self.links = layout.links;
    }

    #[cfg(test)]
    fn text(&self) -> String {
        let line = |l: &Shown| {
            l.pieces
                .iter()
                .map(|p| p.text.as_str())
                .collect::<String>()
                .trim_end()
                .to_owned()
        };
        self.lines.iter().map(line).collect::<Vec<_>>().join("\n")
    }
}

#[derive(Default)]
struct Table {
    aligned: Vec<Alignment>,
    rows: Vec<Vec<Vec<Piece>>>,
}

/// What a block inside a list or a quotation is led by: once, then on every line after.
struct Hang {
    first: Option<Piece>,
    rest: Piece,
    /// An ordered list's next number.
    number: Option<u64>,
    is_list: bool,
}

/// How many quotes and lists are shown one inside another.
const DEEPEST: usize = 40;

struct Layout<'c> {
    commits: &'c Commits,
    wide: usize,
    theme: Theme,
    lines: Vec<Shown>,
    links: Vec<Hit>,
    styles: Vec<Drawn>,
    run: Vec<Piece>,
    link: Option<usize>,
    hangs: Vec<Hang>,
    code: Option<String>,
    table: Option<Table>,
    headings: Vec<(String, usize)>,
    /// In a list whose items have no blank lines between them.
    tight: bool,
}

impl Layout<'_> {
    fn style(&self) -> Drawn {
        self.styles.last().copied().unwrap_or_default()
    }

    fn push(&mut self, style: Drawn) {
        self.styles.push(self.style().patch(style));
    }

    fn say(&mut self, text: &str, style: Drawn) {
        let text = harmless(text);
        let mut from = 0;
        let mut add = |text: &str, style: Drawn, link: Option<usize>| {
            if !text.is_empty() {
                self.run.push(Piece {
                    text: text.to_owned(),
                    style,
                    link,
                });
            }
        };
        if self.link.is_none() {
            for at in shown::hashes(&text) {
                let hash = slice(&text, at.start, at.end);
                if let Some(sha) = self.commits.called(hash) {
                    add(slice(&text, from, at.start), style, None);
                    add(hash, style.patch(self.theme.link()), Some(self.links.len()));
                    self.links.push(Hit::Commit(sha.to_owned()));
                    from = at.end;
                }
            }
        }
        add(slice(&text, from, text.len()), style, self.link);
    }

    fn blank(&mut self) {
        if self.lines.last().is_some_and(|l| !l.pieces.is_empty()) {
            self.lines.push(Shown::default());
        }
    }

    /// What goes before the next line.
    fn lead(&mut self) -> Vec<Piece> {
        self.hangs
            .iter_mut()
            .filter(|h| !h.is_list)
            .map(|h| h.first.take().unwrap_or_else(|| h.rest.clone()))
            .collect()
    }

    fn room(&self) -> usize {
        let taken: usize = self
            .hangs
            .iter()
            .filter(|h| !h.is_list)
            .map(|h| width(&h.rest.text))
            .sum();
        self.wide.saturating_sub(taken).max(8)
    }

    /// Lay out what has been gathered as a paragraph.
    fn flush(&mut self) {
        let run = std::mem::take(&mut self.run);
        if run.is_empty() {
            return;
        }
        for line in broken(run, self.room()) {
            let mut pieces = self.lead();
            pieces.extend(line);
            self.lines.push(Shown { pieces, code: false });
        }
    }

    fn event(&mut self, event: Event<'_>) {
        let theme = self.theme;
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) => match &mut self.code {
                Some(code) => code.push_str(&text),
                None => self.say(&text, self.style()),
            },
            Event::Code(text) => self.say(&text, self.style().fg(theme.green).bg(theme.raised)),
            Event::SoftBreak => self.say(" ", self.style()),
            Event::HardBreak => self.flush(),
            Event::Rule => {
                self.blank();
                let style = Drawn::new().fg(theme.lines);
                self.lines.push(Shown {
                    pieces: vec![Piece {
                        text: "─".repeat(self.wide),
                        style,
                        link: None,
                    }],
                    code: false,
                });
                self.blank();
            }
            Event::TaskListMarker(done) => self.say(if done { "☑ " } else { "☐ " }, self.style()),
            Event::Html(text) | Event::InlineHtml(text) => self.say(text.trim_end_matches('\n'), theme.faint()),
            Event::InlineMath(text) | Event::DisplayMath(text) | Event::FootnoteReference(text) => {
                self.say(&text, self.style())
            }
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        let theme = self.theme;
        match tag {
            Tag::Paragraph if !self.tight => self.blank_unless_led(),
            Tag::Heading { level, .. } => {
                self.blank();
                let style = theme.strong(theme.title);
                self.push(match level {
                    HeadingLevel::H1 => style,
                    HeadingLevel::H2 => theme.strong(theme.accent),
                    _ => Drawn::new().fg(theme.title),
                });
            }
            Tag::BlockQuote(_) => {
                self.blank_unless_led();
                let bar = Piece {
                    text: "▎ ".to_owned(),
                    style: Drawn::new().fg(theme.title),
                    link: None,
                };
                self.hangs.push(Hang {
                    first: None,
                    rest: bar,
                    number: None,
                    is_list: false,
                });
                self.push(theme.faint());
            }
            Tag::CodeBlock(_) => {
                self.flush();
                self.blank_unless_led();
                self.code = Some(String::new());
            }
            Tag::List(number) => {
                self.flush();
                if !self.hangs.iter().any(|h| h.is_list) {
                    self.blank_unless_led();
                }
                let nothing = Piece {
                    text: String::new(),
                    style: Drawn::new(),
                    link: None,
                };
                self.hangs.push(Hang {
                    first: None,
                    rest: nothing,
                    number,
                    is_list: true,
                });
                self.tight = true;
            }
            Tag::Item => {
                self.flush();
                let depth = self.hangs.iter().filter(|h| h.is_list).count();
                let number = self
                    .hangs
                    .iter_mut()
                    .rev()
                    .find(|h| h.is_list)
                    .and_then(|h| h.number.as_mut());
                let mark = match number {
                    Some(n) => {
                        *n += 1;
                        format!("{}. ", *n - 1)
                    }
                    None => if depth % 2 == 1 { "• " } else { "◦ " }.to_owned(),
                };
                let rest = Piece {
                    text: " ".repeat(width(&mark)),
                    style: Drawn::new(),
                    link: None,
                };
                let first = Piece {
                    text: mark,
                    style: Drawn::new().fg(theme.title),
                    link: None,
                };
                self.hangs.push(Hang {
                    first: Some(first),
                    rest,
                    number: None,
                    is_list: false,
                });
                self.tight = true;
            }
            Tag::Table(aligned) => {
                self.blank_unless_led();
                self.table = Some(Table {
                    aligned,
                    rows: Vec::new(),
                });
            }
            Tag::TableHead => {
                self.push(theme.bold());
                self.table_row();
            }
            Tag::TableRow => self.table_row(),
            Tag::Emphasis => self.push(Drawn::new().add_modifier(Modifier::ITALIC)),
            Tag::Strong => self.push(theme.bold()),
            Tag::Strikethrough => self.push(Drawn::new().add_modifier(Modifier::CROSSED_OUT)),
            Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } => {
                self.link = Some(self.links.len());
                self.links.push(Hit::Link(dest_url.into_string()));
                self.push(theme.link());
            }
            Tag::HtmlBlock => self.blank_unless_led(),
            _ => {}
        }
    }

    /// A blank line before a block, unless it's the first in an item, which goes by its mark.
    fn blank_unless_led(&mut self) {
        if self.hangs.iter().all(|h| h.first.is_none()) {
            self.blank();
        }
    }

    fn table_row(&mut self) {
        if let Some(table) = &mut self.table {
            table.rows.push(Vec::new());
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph | TagEnd::HtmlBlock => {
                self.flush();
                if !self.tight {
                    self.blank();
                }
            }
            TagEnd::Heading(_) => {
                let said: String = self.run.iter().map(|p| p.text.as_str()).collect();
                self.headings.push((said, self.lines.len()));
                self.flush();
                self.styles.pop();
                self.blank();
            }
            TagEnd::BlockQuote(_) => {
                self.flush();
                self.hangs.pop();
                self.styles.pop();
                self.blank();
            }
            TagEnd::CodeBlock => {
                let code = self.code.take().unwrap_or_default();
                let style = Drawn::new().fg(self.theme.green);
                let room = self.room();
                for line in code.trim_end_matches('\n').split('\n') {
                    let mut rest = format!(" {}", harmless(&line.replace('\t', "    ")));
                    loop {
                        let (now, after) = cut(&rest, room);
                        let mut pieces = self.lead();
                        pieces.push(Piece {
                            text: now,
                            style,
                            link: None,
                        });
                        self.lines.push(Shown { pieces, code: true });
                        if after.is_empty() {
                            break;
                        }
                        rest = after;
                    }
                }
                self.blank();
            }
            TagEnd::List(_) => {
                self.flush();
                self.hangs.pop();
                self.tight = self.hangs.iter().any(|h| h.is_list);
                if !self.tight {
                    self.blank();
                }
            }
            TagEnd::Item => {
                self.flush();
                // An item with nothing in it still has its mark.
                if let Some(Hang { first: Some(mark), .. }) = self.hangs.last_mut().map(|h| Hang {
                    first: h.first.take(),
                    rest: h.rest.clone(),
                    number: None,
                    is_list: false,
                }) {
                    let mut pieces = self.lead();
                    pieces.pop();
                    pieces.push(mark);
                    self.lines.push(Shown { pieces, code: false });
                }
                self.hangs.pop();
            }
            TagEnd::TableCell => {
                let cell = std::mem::take(&mut self.run);
                if let Some(row) = self.table.as_mut().and_then(|t| t.rows.last_mut()) {
                    row.push(cell);
                }
            }
            TagEnd::TableHead => drop(self.styles.pop()),
            TagEnd::Table => self.lay_table(),
            TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough => drop(self.styles.pop()),
            TagEnd::Link | TagEnd::Image => {
                self.link = None;
                self.styles.pop();
            }
            _ => {}
        }
    }

    fn lay_table(&mut self) {
        let Some(table) = self.table.take() else {
            return;
        };
        let wide = |cell: &Vec<Piece>| cell.iter().map(|p| width(&p.text)).sum::<usize>();
        let many = table.rows.iter().map(Vec::len).max().unwrap_or(0);
        let mut columns: Vec<usize> = (0..many)
            .map(|n| {
                table
                    .rows
                    .iter()
                    .filter_map(|r| r.get(n))
                    .map(wide)
                    .max()
                    .unwrap_or(0)
                    .max(1)
            })
            .collect();
        // Too wide: take from the widest until it fits.
        let room = self.room().saturating_sub(3 * many.saturating_sub(1));
        let at_most = |most: usize| columns.iter().map(|w| (*w).min(most)).sum::<usize>();
        let widest = columns.iter().copied().max().unwrap_or(0);
        if at_most(widest) > room {
            let (mut fits, mut over) = (4, widest.max(5));
            while over - fits > 1 {
                let most = usize::midpoint(fits, over);
                if at_most(most) > room { over = most } else { fits = most }
            }
            // What's left over is too little for a column more in each.
            let mut spare = room.saturating_sub(at_most(fits));
            for w in columns.iter_mut().filter(|w| **w > fits) {
                *w = fits + usize::from(spare > 0);
                spare = spare.saturating_sub(1);
            }
        }
        let line = Drawn::new().fg(self.theme.lines);
        let ruled = |text: &str| Piece {
            text: text.to_owned(),
            style: line,
            link: None,
        };
        for (n, row) in table.rows.into_iter().enumerate() {
            let mut cells: Vec<Vec<Vec<Piece>>> = row
                .into_iter()
                .zip(&columns)
                .map(|(cell, w)| broken(cell, *w))
                .collect();
            let high = cells.iter().map(Vec::len).max().unwrap_or(0).max(1);
            for k in 0..high {
                let mut pieces = self.lead();
                for (c, w) in columns.iter().enumerate() {
                    if c > 0 {
                        pieces.push(ruled(" │ "));
                    }
                    let said = cells
                        .get_mut(c)
                        .and_then(|lines| lines.get_mut(k))
                        .map(std::mem::take)
                        .unwrap_or_default();
                    let spare = w.saturating_sub(wide(&said));
                    let before = match table.aligned.get(c) {
                        Some(Alignment::Right) => spare,
                        Some(Alignment::Center) => spare / 2,
                        _ => 0,
                    };
                    pieces.push(ruled(&" ".repeat(before)));
                    pieces.extend(said);
                    pieces.push(ruled(&" ".repeat(spare - before)));
                }
                self.lines.push(Shown { pieces, code: false });
            }
            if n == 0 {
                let mut pieces = self.lead();
                pieces.push(ruled(
                    &columns.iter().map(|w| "─".repeat(*w)).collect::<Vec<_>>().join("─┼─"),
                ));
                self.lines.push(Shown { pieces, code: false });
            }
        }
        self.blank();
    }
}

/// The first columns of a text, at least a character, and the rest.
fn cut(text: &str, columns: usize) -> (String, String) {
    let mut used = 0;
    let at = text.grapheme_indices(true).find(|(n, g)| {
        used += width(g);
        used > columns && *n > 0
    });
    let (one, two) = text.split_at(at.map_or(text.len(), |(n, _)| n));
    (one.to_owned(), two.to_owned())
}

/// Pieces broken into lines between words.
fn broken(run: Vec<Piece>, columns: usize) -> Vec<Vec<Piece>> {
    let mut lines: Vec<Vec<Piece>> = vec![Vec::new()];
    let mut used = 0;
    let add = |lines: &mut Vec<Vec<Piece>>, text: &str, like: &Piece| {
        if let Some(line) = lines.last_mut() {
            match line.last_mut() {
                Some(last) if last.style == like.style && last.link == like.link => last.text.push_str(text),
                _ => line.push(Piece {
                    text: text.to_owned(),
                    ..*like
                }),
            }
        }
    };
    // Words may run across pieces, as "**bold**." does: gather one before deciding where it goes.
    let mut word: Vec<(String, usize)> = Vec::new();
    let place = |lines: &mut Vec<Vec<Piece>>, word: &mut Vec<(String, usize)>, used: &mut usize| {
        let wide: usize = word.iter().map(|(t, _)| width(t)).sum();
        if *used > 0 && *used + wide > columns {
            lines.push(Vec::new());
            *used = 0;
        }
        for (text, n) in word.drain(..) {
            let Some(like) = run.get(n) else { continue };
            let mut rest = text;
            while *used + width(&rest) > columns && columns > 0 {
                let (now, after) = cut(&rest, columns.saturating_sub(*used).max(1));
                add(lines, &now, like);
                if after.is_empty() {
                    return;
                }
                lines.push(Vec::new());
                *used = 0;
                rest = after;
            }
            *used += width(&rest);
            add(lines, &rest, like);
        }
    };
    for (n, piece) in run.iter().enumerate() {
        for bit in piece.text.split_inclusive(' ') {
            let (said, space) = bit.strip_suffix(' ').map_or((bit, false), |b| (b, true));
            word.push((said.to_owned(), n));
            if space {
                place(&mut lines, &mut word, &mut used);
                if used > 0 && used < columns {
                    used += 1;
                    if let Some(line) = lines.last_mut() {
                        line.push(Piece {
                            text: " ".to_owned(),
                            ..*piece
                        });
                    }
                } else if used > 0 {
                    lines.push(Vec::new());
                    used = 0;
                }
            }
        }
    }
    place(&mut lines, &mut word, &mut used);
    if lines.len() > 1 && lines.last().is_some_and(Vec::is_empty) {
        lines.pop();
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn laid(markdown: &str, wide: usize) -> Page {
        let mut page = Page::of(markdown);
        page.lay_out(wide, &super::super::theme::DARK, &Commits::default());
        page
    }

    /// Only the hashes that are commits' lead to them, but for in a link, which leads elsewhere, and in a block of
    /// code, which is shown as it is.
    #[test]
    fn hashes_of_commits_are_linked() {
        let said = "Broke in abc1234, not def5678; `abc1234` too.\n\n[since abc1234](x.md)\n\n```\nabc1234\n```\n";
        let commits = Commits::of(&[("abc1234", Some("abc1234000")), ("def5678", None)]);
        let mut page = Page::of(said);
        page.lay_out(80, &super::super::theme::DARK, &commits);
        let to = Hit::Commit("abc1234000".to_owned());
        assert_eq!(page.links, [to.clone(), to.clone(), Hit::Link("x.md".to_owned())]);
        let linked: Vec<&str> = page
            .lines
            .iter()
            .flat_map(|l| &l.pieces)
            .filter(|p| p.link.is_some())
            .map(|p| p.text.as_str())
            .collect();
        assert_eq!(linked.concat(), "abc1234abc1234since abc1234");
        assert!(
            page.text().starts_with("Broke in abc1234, not def5678; abc1234 too."),
            "{}",
            page.text()
        );

        // A commit's message isn't Markdown: its lines are kept, and nothing in it is marked up.
        page.set_plain("# One\n  * two abc1234\n\nthree");
        page.lay_out(80, &super::super::theme::DARK, &commits);
        assert_eq!(page.text(), "# One\n  * two abc1234\n\nthree");
        assert_eq!(page.links, [to]);
        page.set_plain("  one two three");
        page.lay_out(10, &super::super::theme::DARK, &commits);
        assert_eq!(page.text(), "  one two\n  three");
    }

    /// Counted in the processor's time, which other work on the machine doesn't change.
    #[cfg(unix)]
    fn soon<T>(work: impl FnOnce() -> T) -> T {
        let time = || rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime).tv_sec;
        let start = time();
        let out = work();
        assert!(time() - start < 10, "{} seconds", time() - start);
        out
    }

    /// Where there's no clock for the processor's time, the time that passes, which allows more.
    #[cfg(not(unix))]
    fn soon<T>(work: impl FnOnce() -> T) -> T {
        let start = std::time::Instant::now();
        let out = work();
        assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
        out
    }

    /// Too deep to show as they are, and once minutes of work.
    #[test]
    fn what_is_nested_very_deep_is_shown() {
        for markdown in [
            format!("{} word\n\nafter", ">".repeat(60_000)),
            format!("{}word\n\nafter", "- ".repeat(20_000)),
        ] {
            let page = soon(|| laid(&markdown, 80));
            let said: String = page
                .lines
                .iter()
                .flat_map(|l| &l.pieces)
                .map(|p| p.text.as_str())
                .collect();
            assert!(said.contains("word") && said.contains("after"), "{said}");
        }
    }

    /// Once a step for each column too many, each a look at all of them.
    #[test]
    fn a_wide_table_is_fitted_at_once() {
        let row = |cell: &str| format!("|{}\n", format!("{cell}|").repeat(900));
        let table = format!("{}{}{}", row("a"), row("-"), row(&"x".repeat(1000)));
        soon(|| laid(&table, 80));
        // The widest give way first, and all of the room is used.
        let page = laid(
            "| a | b | c |\n|---|---|---|\n| xx | yyyyyyyyyyyyyyyyyyyy | zzzzzzzzzzzzzzzzzzzz |",
            30,
        );
        let widest = page.text().lines().map(|l| l.chars().count()).max();
        assert_eq!(widest, Some(30), "{}", page.text());
    }

    #[test]
    fn every_kind_of_block() {
        let page = laid(
            "# One\n\nSome **bold** words, `code` and a [link](x.md#two).\n\n- a\n- b\n  1. deep\n  2. er\n\n  more\n- [x] done\n\n> said\n> so\n\n```sh\nls  -l\n```\n\n| a | bb |\n|---|---:|\n| 1 | 2 |\n\n---\n\n## Two\nend",
            24,
        );
        assert_eq!(
            page.text(),
            "One\n\nSome bold words, code\nand a link.\n\n• a\n• b\n  1. deep\n  2. er\n  more\n• ☑ done\n\n▎ said so\n\n ls  -l\n\na │ bb\n──┼───\n1 │  2\n\n────────────────────────\n\nTwo\n\nend"
        );
        assert_eq!(page.links, [Hit::Link("x.md#two".to_owned())]);
        assert_eq!(
            page.headings
                .iter()
                .map(|h| (h.anchor.as_str(), h.line))
                .collect::<Vec<_>>(),
            [("one", 0), ("two", 22)]
        );
    }

    #[test]
    fn long_words_and_wide_letters_fit() {
        for wide in [8, 11, 20] {
            let page = laid(
                "a https://example.com/a/very/long/address **and日本語日本語日本語** x\n\n```\n0123456789012345678901234567\n```",
                wide,
            );
            for line in page.text().lines() {
                assert!(width(line) <= wide, "{wide}: {line:?}");
            }
        }
    }

    #[test]
    fn it_never_acts_on_the_terminal() {
        assert!(
            !laid("a\u{1b}]0;x\u{7} `\u{1b}[2J`\n\n```\n\u{1b}[31m\n```", 40)
                .text()
                .contains('\u{1b}')
        );
    }
}
