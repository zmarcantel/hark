//! The terminal UI without a terminal: keys in, and the screen it draws as text.

use std::{path::Path, sync::Arc};

use hark_core::{change::workspace::Loaded, config::Env, format::item::ItemId};
use hark_tui::{App, Code, DARK, Key, Theme, picture};
use ratatui::{
    buffer::Buffer,
    crossterm::event::{Event, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    layout::{Position, Rect},
};

pub struct Screen {
    pub app: App,
    pub buffer: Buffer,
    /// Where typing goes.
    pub typing: Option<Position>,
}

/// What a person's environment would say, with nothing in it but who they are.
pub fn env(me: Option<&str>) -> Arc<Env> {
    Arc::new(Env {
        me: me.map(str::to_owned),
        ..Env::default()
    })
}

impl Screen {
    pub fn of(root: &Path) -> Screen {
        Screen::with(root, &env(None), (160, 50))
    }

    pub fn with(root: &Path, env: &Arc<Env>, size: (u16, u16)) -> Screen {
        Screen::started(App::new(Loaded::load(root, env), DARK, None, None), size)
    }

    pub fn at(root: &Path, under: Option<&str>, item: Option<&str>) -> Screen {
        let env = env(None);
        let app = App::new(
            Loaded::load(root, &env),
            DARK,
            under.map(ItemId::from),
            item.map(ItemId::from),
        );
        Screen::started(app, (160, 50))
    }

    /// Open at an item, with these settings.
    pub fn at_with(root: &Path, env: &Arc<Env>, item: &str) -> Screen {
        let app = App::new(Loaded::load(root, env), DARK, None, Some(ItemId::from(item)));
        Screen::started(app, (160, 50))
    }

    pub fn started(app: App, (width, height): (u16, u16)) -> Screen {
        let mut screen = Screen {
            app,
            buffer: Buffer::empty(Rect {
                x: 0,
                y: 0,
                width,
                height,
            }),
            typing: None,
        };
        screen.settle();
        screen
    }

    pub fn draw(&mut self) {
        self.typing = self.app.draw(&mut self.buffer);
    }

    pub fn settle(&mut self) {
        self.app.settle();
        self.draw();
    }

    /// Press keys, by their names, separated by spaces.
    pub fn press(&mut self, keys: &str) -> &mut Screen {
        for key in keys.split(' ') {
            let known = Key::parse(key);
            assert!(known.is_some(), "no key {key}");
            known.into_iter().for_each(|k| self.app.key(k));
            self.settle();
        }
        self
    }

    /// Type text, a letter at a time.
    pub fn say(&mut self, text: &str) -> &mut Screen {
        for c in text.chars() {
            self.app.key(if c == ' ' {
                Key::SPACE
            } else {
                Key::plain(Code::Char(c))
            });
        }
        self.settle();
        self
    }

    /// Type text in the place of what's there, and press enter.
    pub fn answer(&mut self, text: &str) -> &mut Screen {
        self.press("ctrl+u").say(text).press("enter")
    }

    pub fn lines(&self) -> Vec<String> {
        let line = |y| {
            (0..self.buffer.area.width)
                .map(|x| self.buffer[(x, y)].symbol())
                .collect::<String>()
                .trim_end()
                .to_owned()
        };
        (0..self.buffer.area.height).map(line).collect()
    }

    pub fn text(&self) -> String {
        self.lines().join("\n")
    }

    pub fn shows(&self, text: &str) -> bool {
        self.text().contains(text)
    }

    /// Where a text is on screen: the column and row of its first letter.
    pub fn find(&self, text: &str) -> Option<(u16, u16)> {
        let (x, y) = self
            .lines()
            .into_iter()
            .enumerate()
            .find_map(|(y, line)| line.split_once(text).map(|(before, _)| (before.chars().count(), y)))?;
        Some((u16::try_from(x).ok()?, u16::try_from(y).ok()?))
    }

    #[track_caller]
    pub fn sees(&mut self, text: &str) -> &mut Screen {
        assert!(self.shows(text), "no {text:?} in\n{}", self.text());
        self
    }

    #[track_caller]
    pub fn misses(&mut self, text: &str) -> &mut Screen {
        assert!(!self.shows(text), "{text:?} in\n{}", self.text());
        self
    }

    #[track_caller]
    pub fn click(&mut self, text: &str) -> &mut Screen {
        let at = self.find(text);
        assert!(at.is_some(), "no {text:?} to click in\n{}", self.text());
        self.mouse(MouseEventKind::Down(MouseButton::Left), at.unwrap_or_default())
    }

    pub fn mouse(&mut self, kind: MouseEventKind, (column, row): (u16, u16)) -> &mut Screen {
        self.app.event(&Event::Mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }));
        self.settle();
        self
    }

    /// The last thing said.
    pub fn said(&self) -> String {
        self.app
            .messages()
            .next_back()
            .map(|(_, text)| text.to_owned())
            .unwrap_or_default()
    }

    pub fn current(&self) -> String {
        self.app.current().map(|i| i.to_string()).unwrap_or_default()
    }

    pub fn picture(&self, theme: &Theme) -> String {
        picture(&self.buffer, theme)
    }
}
