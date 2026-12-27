//! Pages: what's looked at now and then, each by a letter, where a tab is for what's looked at all day.

use ratatui::layout::Rect;

use super::{
    canvas::{Canvas, Hit, cells},
    frame::{EDITS, NEXT_LIST, Tell, frame},
    jobs::{Found, Subject},
    keys::{Code, Key, Modifiers},
    list::List,
    main_screen::{filter, status},
    state::{Layer, State, Step, Wheel},
    views::{Coverage, Stack, Told, View},
};
use hark_core::{
    format::item::ItemId,
    keys::{Action, Global, Look},
    show::style::{Line, Style},
};

/// Each page, the letter that chooses it, and what it's for: the one list of them.
pub const PAGES: [(Look, char, &str); 4] = [
    (Look::CatchUp, 'c', "where you were, and what happened since"),
    (Look::Standup, 's', "what changed, and where things stand"),
    (Look::Stack, 'k', "open work by what has to come before it"),
    (Look::Coverage, 'v', "which parts of the design documents have items"),
];

pub fn is_page(look: Look) -> bool {
    PAGES.iter().any(|(page, ..)| *page == look)
}

/// The list of them, for a letter to choose from.
pub struct Pages(List<Look>);

impl Default for Pages {
    fn default() -> Pages {
        Pages(List::of(PAGES.iter().map(|(look, ..)| *look).collect()))
    }
}

impl Pages {
    fn go(state: &mut State, look: Look) -> Step {
        state.open(PageScreen::new(look));
        Step::Close
    }
}

impl Layer for Pages {
    fn draw(&mut self, _: &State, canvas: &mut Canvas<'_>) {
        let area = canvas.dialog(70, cells(PAGES.len()) + 2, "Pages");
        let rows = Rect {
            height: area.height.saturating_sub(2),
            ..area
        };
        self.0.draw(canvas, rows, 0, true, |n, _, _| {
            let Some((look, letter, about)) = PAGES.get(n) else {
                return Line::default();
            };
            Line::plain(" ")
                .with(Style::CHOSEN, letter.to_string())
                .and(format!("  {:<10}", look.title()))
                .with(Style::DIM, *about)
        });
        canvas.keys(area, "its letter, or ↑↓ and enter, goes there · escape cancels");
    }

    fn key(&mut self, state: &mut State, key: Key) -> Step {
        if let Key(
            Modifiers {
                ctrl: false,
                alt: false,
                ..
            },
            Code::Char(typed),
        ) = key
            && let Some((look, ..)) = PAGES.iter().find(|(_, letter, _)| *letter == typed)
        {
            return Pages::go(state, *look);
        }
        match key {
            Key::ESCAPE => return Step::Close,
            Key::ENTER => {
                if let Some(look) = self.0.chosen().copied() {
                    return Pages::go(state, look);
                }
            }
            Key::UP | Key::DOWN => self.0.round(key == Key::DOWN),
            _ => {}
        }
        Step::Stay
    }

    fn click(&mut self, state: &mut State, hit: &Hit) -> Step {
        let Hit::Row { row, .. } = hit else {
            return Step::Stay;
        };
        self.0.go_to(*row);
        self.key(state, Key::ENTER)
    }
}

/// One of them, over the whole screen.
pub struct PageScreen {
    look: Look,
    view: Box<dyn View>,
}

impl PageScreen {
    pub fn new(look: Look) -> PageScreen {
        let view: Box<dyn View> = match look {
            Look::CatchUp => Box::new(Told::new(Subject::CatchUp)),
            Look::Stack => Box::new(Stack::default()),
            Look::Coverage => Box::new(Coverage::default()),
            _ => Box::new(Told::new(Subject::Standup)),
        };
        PageScreen { look, view }
    }
}

impl Layer for PageScreen {
    fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>) {
        let keys: Vec<Tell> = [Tell::Key(Key::ESCAPE, "Back"), Tell::Do(Action::Global(Global::Keys))]
            .into_iter()
            .chain(self.view.has_lists().then_some(NEXT_LIST))
            .chain([Look::Pages, Look::RootHere, Look::HideDone, Look::Search].map(|l| Tell::Do(l.into())))
            .chain(EDITS)
            .collect();
        let area = frame(state, canvas, self.look.title(), &state.root_label(), &keys);
        let rest = canvas.band(area, [status(state, None)], 3);
        self.view.draw(state, canvas, rest);
    }

    fn key(&mut self, state: &mut State, key: Key) -> Step {
        if key == Key::ESCAPE {
            return Step::Close;
        }
        let is_filter = |a| matches!(a, Action::Look(look) if FILTERS.contains(&look));
        if let Some(Action::Look(look)) = state.keymap.action(key, is_filter) {
            let current = self.view.current(state);
            filter(state, look, current);
            return Step::Stay;
        }
        if self.view.key(state, key) {
            Step::Stay
        } else {
            Step::Pass
        }
    }

    fn click(&mut self, state: &mut State, hit: &Hit) -> Step {
        self.view.click(state, hit);
        Step::Stay
    }

    fn wheel(&mut self, state: &mut State, down: bool, at: Wheel) {
        self.view.wheel(state, down, at);
    }

    fn refresh(&mut self, state: &mut State, _: bool) -> Step {
        self.view.refresh(state);
        Step::Stay
    }

    fn arrived(&mut self, state: &mut State, found: &Found) {
        self.view.arrived(state, found);
    }

    fn fills(&self) -> bool {
        true
    }

    fn edits(&self) -> bool {
        true
    }

    fn is_page(&self) -> bool {
        true
    }

    fn current(&self, state: &State) -> Option<ItemId> {
        self.view.current(state)
    }
}

/// What narrows what a page shows, without leaving it.
const FILTERS: [Look; 5] = [
    Look::RootHere,
    Look::WholePlan,
    Look::Team,
    Look::HideDone,
    Look::Search,
];
