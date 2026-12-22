//! One commit, whole: what it says, and what it's about. Items lead to it, and it to items.

use std::sync::Arc;

use ratatui::layout::Rect;
use unicode_segmentation::UnicodeSegmentation;

use super::{
    canvas::{Canvas, Hit, cells},
    frame::{Tell, frame},
    item::ItemScreen,
    jobs::{Found, Work},
    keys::Key,
    list::{Section, Sections},
    markdown::Page,
    state::{Layer, State, Step, Wheel},
    views::text_and_side,
};
use hark_core::{
    format::item::ItemId,
    history::shown::{self, Shown, Touched},
    keys::{Action, Global},
    plan::Plan,
    show::render::{self, Beside},
    show::style::{Color, Line, Style},
    text,
};

const NAMES: usize = 0;
const CHANGES: usize = 1;
const FILES: usize = 2;
const MOST: usize = 14;

/// What a row at the side is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    Item(ItemId),
    /// By its hash.
    Commit(String),
    /// Which of a commit's files.
    File(usize),
}

pub struct CommitScreen {
    sha: String,
    shown: Option<Box<Shown>>,
    /// The plan it was read with: another may say what an id meant another way.
    read_with: Option<Arc<Plan>>,
    page: Page,
    side: Sections<Row>,
    on_side: bool,
}

impl CommitScreen {
    pub fn new(sha: &str) -> CommitScreen {
        let mut parts = vec![
            Section::new("Names", false, MOST),
            Section::new("Changes", false, MOST),
            Section::new("Files", true, usize::MAX),
        ];
        parts.iter_mut().for_each(|p| p.text = Some(vec![Line::dim("…")]));
        CommitScreen {
            sha: sha.to_owned(),
            shown: None,
            read_with: None,
            page: Page::default(),
            side: Sections::of(parts),
            on_side: true,
        }
    }

    fn read(&self, state: &mut State) {
        if self.read_with.as_ref().is_some_and(|p| Arc::ptr_eq(p, state.plan())) {
            return;
        }
        let sha = self.sha.clone();
        state.spawn(Work::Commit, move |plan| match shown::commit(plan, &sha) {
            Ok(shown) => Found::Commit {
                sha,
                shown: shown.map(Box::new),
            },
            Err(why) => Found::Failed(why.to_string()),
        });
    }
}

/// The end of a path matters most: what doesn't fit goes from its start.
fn end_of(path: &str, columns: usize) -> String {
    if text::width(path) <= columns {
        return path.to_owned();
    }
    let mut rest = path.graphemes(true);
    while text::width(rest.as_str()) + 1 > columns && rest.next().is_some() {}
    format!("…{}", rest.as_str())
}

fn file_line(file: &Touched, columns: usize) -> Line {
    let color = match file.how {
        'A' => Color::Green,
        'D' => Color::Red,
        _ => Color::Yellow,
    };
    let path = file
        .was
        .as_ref()
        .map_or_else(|| file.path.clone(), |was| format!("{was} → {}", file.path));
    let (added, removed) = match file.lines {
        Some((added, removed)) => (format!("+{added}"), format!("−{removed}")),
        None => (String::new(), "binary".to_owned()),
    };
    let counts = text::width(&added) + text::width(&removed) + 1;
    let room = columns.saturating_sub(counts + 4);
    let path = end_of(&path.replace(['\n', '\t'], " "), room);
    Line::styled(Style::color(color), format!("{} ", file.how))
        .and(&path)
        .pad(columns.saturating_sub(counts))
        .with(Style::color(Color::Green), added)
        .and(" ")
        .with(
            if file.lines.is_some() {
                Style::color(Color::Red)
            } else {
                Style::DIM
            },
            removed,
        )
}

impl Layer for CommitScreen {
    fn fills(&self) -> bool {
        true
    }

    fn refresh(&mut self, state: &mut State, _: bool) -> Step {
        self.read(state);
        Step::Stay
    }

    fn tick(&mut self, state: &mut State) {
        if !state.jobs.busy(Work::Commit) {
            self.read(state);
        }
        state.look_up(self.page.hashes());
    }

    fn arrived(&mut self, state: &mut State, found: &Found) {
        let Found::Commit { sha, shown } = found else { return };
        if *sha != self.sha {
            return;
        }
        self.read_with = Some(Arc::clone(state.plan()));
        let Some(shown) = shown else {
            state.warn(format!("There's no commit {} here.", text::slice_to(sha, 7)));
            return;
        };
        self.page.set_plain(shown.rest());
        state.look_up(self.page.hashes());
        let items = |ids: Vec<&ItemId>| ids.into_iter().cloned().map(Row::Item).collect();
        self.side
            .set(NAMES, items(shown.named.iter().map(|(id, _)| id).collect()));
        self.side.set(CHANGES, items(shown.changed.iter().collect()));
        self.side.set(FILES, (0..shown.files.len()).map(Row::File).collect());
        self.side.parts.iter_mut().for_each(|p| p.text = None);
        self.side.settle();
        self.shown = Some(shown.clone());
    }

    fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>) {
        let keys = [
            Tell::Do(Action::Global(Global::Keys)),
            Tell::Key(Key::ESCAPE, "Back"),
            Tell::Key(Key::ENTER, "Open"),
            Tell::Key(Key::TAB, "Next list"),
        ];
        let short = self
            .shown
            .as_ref()
            .map_or(text::slice_to(&self.sha, 7), |s| s.commit.short.as_str());
        let area = frame(state, canvas, short, "commit", &keys);
        let wide = area.width.saturating_sub(2);
        let about = self.shown.as_ref().map(|s| {
            [
                Line::styled(Style::BOLD, &s.commit.subject),
                Line::styled(Style::color(Color::Blue), s.author()).with(Style::DIM, format!("  {}", s.commit.date)),
                Line::dim(&s.commit.sha),
            ]
        });
        let lines: Vec<Line> = about
            .into_iter()
            .flatten()
            .flat_map(|l| l.wrapped(wide.into()))
            .collect();
        let high = cells(lines.len()).min(area.height / 2);
        canvas.fill(Rect { height: high, ..area }, canvas.theme.raised);
        for (y, line) in (area.y..area.y + high).zip(lines) {
            canvas.line(area.x + 1, y, wide, line);
        }
        let body = Rect {
            y: area.y + high,
            height: area.height.saturating_sub(high),
            ..area
        };
        let (words, side) = text_and_side(canvas, body);
        self.page.draw(canvas, words, &state.commits);
        let (plan, shown) = (state.plan(), self.shown.as_ref());
        self.side
            .draw(canvas, side, 0, self.on_side, |part, row, width| match row {
                Row::Item(id) => {
                    let trailer = shown
                        .filter(|_| part == NAMES)
                        .and_then(|s| s.named.iter().find(|(n, _)| n == id)?.1.clone())
                        .unwrap_or_default();
                    let room = width.saturating_sub(if trailer.is_empty() {
                        0
                    } else {
                        text::width(&trailer) + 2
                    });
                    // One that's archived or gone has no page to open.
                    let line = match plan.get(id) {
                        Some(item) => render::fitted(plan, item, room, Beside::default()).linked(id.to_string()),
                        None => Line::dim(format!("  {id}  not in the plan now")),
                    };
                    if trailer.is_empty() {
                        line
                    } else {
                        line.pad(room).with(Style::DIM, format!("  {trailer}"))
                    }
                }
                Row::File(n) => shown
                    .and_then(|s| s.files.get(*n))
                    .map(|f| file_line(f, width))
                    .unwrap_or_default(),
                Row::Commit(_) => Line::default(),
            });
    }

    fn key(&mut self, state: &mut State, key: Key) -> Step {
        match key {
            Key::ESCAPE | Key::BACKSPACE => return Step::Close,
            Key::TAB | Key::BACK_TAB => {
                let forward = key == Key::TAB;
                self.on_side = if self.on_side {
                    self.side.next(forward)
                } else {
                    self.side.first(forward)
                };
            }
            Key::ENTER if self.on_side => {
                if let Some(Row::Item(id)) = self.side.chosen()
                    && state.plan().get(id).is_some()
                {
                    state.open(ItemScreen::new(id));
                }
            }
            _ if self.on_side && self.side.list().is_some_and(|l| l.moved(key)) => {}
            _ if !self.on_side && self.page.moved(key) => {}
            _ => return Step::Pass,
        }
        Step::Stay
    }

    fn click(&mut self, state: &mut State, hit: &Hit) -> Step {
        if let Hit::Row { list, row, .. } = hit {
            let already = self.on_side && self.side.focus == *list;
            (self.on_side, self.side.focus) = (true, *list);
            if self.side.list().is_some_and(|l| l.clicked(*row)) && already {
                self.key(state, Key::ENTER);
            }
        }
        Step::Stay
    }

    fn wheel(&mut self, _: &mut State, down: bool, at: Wheel) {
        if at.right {
            self.side.scroll(down)
        } else {
            self.page.wheel(down)
        }
    }
}
