//! A design document, with the items that link to it beside it.

use std::path::{Path, PathBuf};

use ratatui::layout::Rect;

use super::{
    canvas::{Canvas, Hit},
    frame::{NEXT_LIST, Tell, frame},
    item::ItemScreen,
    keys::Key,
    links::follow,
    list::List,
    markdown::Page,
    state::{Layer, State, Step, Wheel},
    views::split,
};
use hark_core::{
    format::docs::{around, resolved},
    format::item::ItemId,
    keys::{Action, Detail, Global},
    show::render,
    show::style::Line,
    storage::files,
};

const LINKED: usize = 0;
const CONTENTS: usize = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum At {
    Text,
    Linked,
    Contents,
}

pub struct DocScreen {
    path: PathBuf,
    /// Its path from the repository, if it's in it.
    title: String,
    page: Page,
    linked: List<(ItemId, String)>,
    /// Its headings' anchors.
    contents: List<String>,
    shows_contents: bool,
    at: At,
}

impl DocScreen {
    pub fn open(state: &mut State, path: &Path, anchor: &str) {
        let (path, root) = (resolved(path), around(&state.plan().root));
        if !path.starts_with(&root) {
            return state.warn(format!("{} is outside the repository", path.display()));
        }
        let text = match files::read(&path) {
            Ok(Some(data)) => String::from_utf8_lossy(&data).into_owned(),
            Ok(None) => return state.warn(format!("{} isn't there", path.display())),
            Err(e) => return state.warn(format!("Can't read {}: {}", path.display(), e.reason())),
        };
        let title = path.strip_prefix(&root).unwrap_or(&path).display().to_string();
        let mut page = Page::of(&text);
        if !anchor.is_empty() && !page.go_to(anchor) {
            state.warn(format!("No section #{anchor} in {title}"));
        }
        let contents = List::of(page.headings.iter().map(|h| h.anchor.clone()).collect());
        state.open(DocScreen {
            path,
            title,
            page,
            linked: List::default(),
            contents,
            shows_contents: false,
            at: At::Text,
        });
    }
}

impl Layer for DocScreen {
    fn fills(&self) -> bool {
        true
    }

    fn refresh(&mut self, state: &mut State, _: bool) -> Step {
        let plan = &state.plan();
        let links = plan.items().flat_map(|i| plan.doc_links(i));
        let mut linked: Vec<(ItemId, String)> = links
            .filter(|l| l.path == self.path)
            .map(|l| (l.item, l.anchor))
            .collect();
        linked.sort();
        linked.dedup();
        self.linked.set(linked);
        if let Ok(Some(data)) = files::read(&self.path) {
            self.page.set(&String::from_utf8_lossy(&data));
            self.contents
                .set(self.page.headings.iter().map(|h| h.anchor.clone()).collect());
        }
        state.look_up(self.page.hashes());
        Step::Stay
    }

    fn tick(&mut self, state: &mut State) {
        state.look_up(self.page.hashes());
    }

    fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>) {
        let keys = [
            Tell::Do(Action::Global(Global::Keys)),
            Tell::Key(Key::ESCAPE, "Back"),
            Tell::Do(Action::Detail(Detail::Contents)),
            NEXT_LIST,
        ];
        let mut area = frame(state, canvas, &self.title, "", &keys);
        if self.shows_contents {
            let (left, at, right) = split(area, (area.width / 4).clamp(16, 40));
            canvas.divider(at, area);
            let over = Rect { x: left.x + 1, ..left };
            canvas.heading(over, "Contents", self.at == At::Contents);
            let rows = Rect {
                y: left.y + 1,
                height: left.height.saturating_sub(1),
                ..left
            };
            let headings = &self.page.headings;
            self.contents
                .draw(canvas, rows, CONTENTS, self.at == At::Contents, |n, _, _| {
                    headings
                        .get(n)
                        .map(|h| Line::plain(" ".repeat(2 * h.level - 1)).and(&h.text))
                        .unwrap_or_default()
                });
            area = right;
        }
        let side = (area.width / 4).max(36).min(area.width * 2 / 5);
        let (left, at, right) = split(area, area.width.saturating_sub(side + 1));
        canvas.divider(at, area);
        let words = Rect {
            x: left.x + 1,
            y: left.y + 1,
            width: left.width.saturating_sub(1),
            height: left.height.saturating_sub(1),
        };
        self.page.draw(canvas, words, &state.commits);
        let over = Rect {
            x: right.x + 1,
            ..right
        };
        canvas.heading(over, "Linked from", self.at == At::Linked);
        let rows = Rect {
            x: right.x + 1,
            y: right.y + 1,
            width: right.width.saturating_sub(2),
            height: right.height.saturating_sub(1),
        };
        self.linked
            .draw(canvas, rows, LINKED, self.at == At::Linked, |_, (id, anchor), width| {
                let anchor = if anchor.is_empty() {
                    "(whole doc)".to_owned()
                } else {
                    format!("#{anchor}")
                };
                let Some(item) = state.plan().get(id) else {
                    return Line::default();
                };
                let room = width.saturating_sub((width / 3).min(hark_core::text::width(&anchor)) + 2);
                render::head(item)
                    .linked(item.id.as_str())
                    .pad(room)
                    .and("  ")
                    .join(Line::dim(anchor))
            });
        if self.linked.is_empty() {
            canvas.nothing(rows, "none");
        }
    }

    fn key(&mut self, state: &mut State, key: Key) -> Step {
        if state
            .keymap
            .action(key, |a| a == Action::Detail(Detail::Contents))
            .is_some()
        {
            self.shows_contents = !self.shows_contents;
            self.at = if self.shows_contents { At::Contents } else { At::Text };
            return Step::Stay;
        }
        match key {
            Key::ESCAPE | Key::BACKSPACE => return Step::Close,
            Key::TAB | Key::BACK_TAB => {
                let order = [At::Text, At::Linked, At::Contents];
                let there = |at: &At| match at {
                    At::Text => true,
                    At::Linked => !self.linked.is_empty(),
                    At::Contents => self.shows_contents,
                };
                let places: Vec<At> = order.into_iter().filter(there).collect();
                let here = places.iter().position(|p| *p == self.at).unwrap_or(0);
                let by = if key == Key::TAB { 1 } else { places.len() - 1 };
                self.at = places.get((here + by) % places.len()).copied().unwrap_or(At::Text);
            }
            Key::ENTER if self.at == At::Linked => {
                if let Some((id, anchor)) = self.linked.chosen().cloned() {
                    if !anchor.is_empty() {
                        self.page.go_to(&anchor);
                    }
                    state.open(ItemScreen::new(&id));
                }
            }
            Key::ENTER if self.at == At::Contents => {
                if let Some(anchor) = self.contents.chosen() {
                    self.page.go_to(anchor);
                }
            }
            _ => {
                let moved = match self.at {
                    At::Text => self.page.moved(key),
                    At::Linked => self.linked.moved(key),
                    At::Contents => self.contents.moved(key),
                };
                if !moved {
                    return Step::Pass;
                }
            }
        }
        Step::Stay
    }

    fn click(&mut self, state: &mut State, hit: &Hit) -> Step {
        match hit {
            Hit::Link(href) => {
                let from = self.path.parent().map(Path::to_owned).unwrap_or_default();
                follow(state, &from, href, |anchor| self.page.go_to(anchor));
            }
            Hit::Row { list: LINKED, row, .. } => {
                let already = std::mem::replace(&mut self.at, At::Linked) == At::Linked;
                if self.linked.clicked(*row) && already {
                    self.key(state, Key::ENTER);
                }
            }
            Hit::Row { row, .. } => {
                self.at = At::Contents;
                self.contents.clicked(*row);
                self.key(state, Key::ENTER);
            }
            _ => {}
        }
        Step::Stay
    }

    fn wheel(&mut self, _: &mut State, down: bool, at: Wheel) {
        if at.right && self.at == At::Linked {
            self.linked.wheel(down)
        } else {
            self.page.wheel(down)
        }
    }
}
