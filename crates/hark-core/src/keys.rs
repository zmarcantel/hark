//! The terminal UI's keys: each action that has one you can change, under `keys:` in your config.

use std::collections::BTreeMap;

use crate::config::{Config, Setting};

macro_rules! actions {
    ($($(#[$doc:meta])* $group:ident { $($variant:ident: $id:literal, $key:literal, $title:literal;)+ })+) => {
        $(
            $(#[$doc])*
            #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
            pub enum $group { $($variant),+ }

            impl From<$group> for Action {
                fn from(action: $group) -> Action {
                    Action::$group(action)
                }
            }

            impl $group {
                /// What your config calls it.
                pub fn id(self) -> &'static str {
                    Action::from(self).id()
                }

                pub fn title(self) -> &'static str {
                    Action::from(self).title()
                }
            }
        )+

        /// Something a key does, by who does it.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Action { $($group($group)),+ }

        impl Action {
            pub const ALL: &[Action] = &[$($(Action::$group($group::$variant)),+),+];

            /// What your config calls it.
            pub fn id(self) -> &'static str {
                match self { $($(Action::$group($group::$variant) => $id),+),+ }
            }

            /// Its keys, unless you say otherwise: several are separated by spaces, and none is empty.
            fn default(self) -> &'static str {
                match self { $($(Action::$group($group::$variant) => $key),+),+ }
            }

            pub fn title(self) -> &'static str {
                match self { $($(Action::$group($group::$variant) => $title),+),+ }
            }
        }
    };
}

actions! {
    /// Anywhere, whatever is in front.
    Global {
        Quit: "quit", "q", "Quit";
        Keys: "keys", "?", "Keys";
        Messages: "messages", "M", "Messages";
        Problems: "problems", "!", "Problems";
        Dismiss: "dismiss", "ctrl+d", "Dismiss";
    }
    /// What the main screen shows, and how.
    Look {
        ForMe: "tab-forme", "1", "For me";
        Now: "tab-now", "2", "Now";
        Outline: "tab-outline", "3", "Outline";
        Browse: "tab-browse", "4", "Browse";
        Waiting: "tab-waiting", "5", "Waiting";
        Gantt: "tab-gantt", "6", "Gantt";
        Decisions: "tab-decisions", "7", "Decisions";
        Pages: "pages", "g", "Pages";
        CatchUp: "page-catchup", "", "Catch-up";
        Standup: "page-standup", "", "Standup";
        Stack: "tab-stack", "", "Stack";
        Coverage: "tab-coverage", "", "Coverage";
        RootHere: "root-here", "z", "Root here";
        WholePlan: "whole-plan", "Z", "Whole plan";
        Team: "team", "T", "Team";
        HideDone: "hide-done", ".", "Hide done";
        FoldDone: "fold-done", ",", "Fold done";
        Search: "search", "/", "Search";
        Workers: "workers", "W", "Workers";
        ZoomIn: "zoom-in", "+ =", "Zoom in";
        ZoomOut: "zoom-out", "-", "Zoom out";
    }
    /// A change to the plan, mostly to the item the cursor is on.
    Edit {
        Status: "status", "s", "Status";
        New: "new", "n", "New";
        NewTop: "new-top", "N", "New at the top";
        Body: "edit", "e", "Edit";
        InEditor: "external-edit", "E", "$EDITOR";
        Go: "go", ":", "Go to";
        Undo: "undo", "u", "Undo";
        Redo: "redo", "ctrl+r", "Redo";
        Title: "title", "t", "Title";
        Drop: "drop", "x", "Drop";
        Duplicate: "duplicate", "X", "Duplicate";
        Move: "move", "m", "Move";
        Require: "require", "r", "Require";
        Unrequire: "unrequire", "R", "Unrequire";
        Impact: "impact", "i", "Impact";
        Estimate: "estimate", "p", "Estimate";
        Due: "due", "d", "Due";
        Labels: "labels", "l", "Labels";
        Assign: "assign", "a", "Assign";
        People: "people", "o", "People";
        Watch: "watch", "w", "Watch";
        Branch: "branch", "b", "Branch";
    }
    /// On an item's page, or a document's.
    Detail {
        Needs: "needs", "[", "Needs";
        Unblocks: "unblocks", "]", "Unblocks";
        Contents: "contents", "c", "Contents";
        CopyLink: "copy-link", "y", "Copy link";
    }
}

/// A key, with what's held down with it, as a config names it: `s`, `W`, `ctrl+e`, `shift+tab`, `f2`.
///
/// A character carries its own case, so shift is never held with one: `shift+w` is `W`, and with ctrl, which
/// makes no difference of case, `ctrl+shift+e` is `ctrl+e`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key(pub Modifiers, pub Code);

/// What may be held down with a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

/// A key on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Code {
    Char(char),
    Space,
    Escape,
    Backspace,
    Enter,
    Tab,
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
    Delete,
    Insert,
    /// f1 to f24.
    F(u8),
}

impl Modifiers {
    pub const NONE: Modifiers = Modifiers {
        ctrl: false,
        alt: false,
        shift: false,
    };
    pub const CTRL: Modifiers = Modifiers {
        ctrl: true,
        ..Modifiers::NONE
    };
    pub const ALT: Modifiers = Modifiers {
        alt: true,
        ..Modifiers::NONE
    };
    pub const SHIFT: Modifiers = Modifiers {
        shift: true,
        ..Modifiers::NONE
    };
}

/// Keys with names of their own, by them.
const NAMED: [(&str, Code); 15] = [
    ("space", Code::Space),
    ("escape", Code::Escape),
    ("backspace", Code::Backspace),
    ("enter", Code::Enter),
    ("tab", Code::Tab),
    ("up", Code::Up),
    ("down", Code::Down),
    ("left", Code::Left),
    ("right", Code::Right),
    ("pageup", Code::PageUp),
    ("pagedown", Code::PageDown),
    ("home", Code::Home),
    ("end", Code::End),
    ("delete", Code::Delete),
    ("insert", Code::Insert),
];

/// Other names that a config may use for keys.
const ALSO: [(&str, Code); 24] = [
    ("question_mark", Code::Char('?')),
    ("exclamation_mark", Code::Char('!')),
    ("colon", Code::Char(':')),
    ("semicolon", Code::Char(';')),
    ("period", Code::Char('.')),
    ("full_stop", Code::Char('.')),
    ("comma", Code::Char(',')),
    ("slash", Code::Char('/')),
    ("backslash", Code::Char('\\')),
    ("plus", Code::Char('+')),
    ("minus", Code::Char('-')),
    ("hyphen", Code::Char('-')),
    ("equals_sign", Code::Char('=')),
    ("underscore", Code::Char('_')),
    ("left_square_bracket", Code::Char('[')),
    ("right_square_bracket", Code::Char(']')),
    ("at", Code::Char('@')),
    ("number_sign", Code::Char('#')),
    ("dollar_sign", Code::Char('$')),
    ("percent_sign", Code::Char('%')),
    ("ampersand", Code::Char('&')),
    ("asterisk", Code::Char('*')),
    ("tilde", Code::Char('~')),
    ("esc", Code::Escape),
];

impl Key {
    pub const ESCAPE: Key = Key::plain(Code::Escape);
    pub const ENTER: Key = Key::plain(Code::Enter);
    pub const TAB: Key = Key::plain(Code::Tab);
    pub const BACK_TAB: Key = Key(Modifiers::SHIFT, Code::Tab);
    pub const SPACE: Key = Key::plain(Code::Space);
    pub const BACKSPACE: Key = Key::plain(Code::Backspace);
    pub const DELETE: Key = Key::plain(Code::Delete);
    pub const UP: Key = Key::plain(Code::Up);
    pub const DOWN: Key = Key::plain(Code::Down);
    pub const LEFT: Key = Key::plain(Code::Left);
    pub const RIGHT: Key = Key::plain(Code::Right);
    pub const PAGE_UP: Key = Key::plain(Code::PageUp);
    pub const PAGE_DOWN: Key = Key::plain(Code::PageDown);
    pub const HOME: Key = Key::plain(Code::Home);
    pub const END: Key = Key::plain(Code::End);

    /// With nothing held.
    pub const fn plain(code: Code) -> Key {
        Key(Modifiers::NONE, code)
    }

    /// With ctrl held.
    pub const fn ctrl(letter: char) -> Key {
        Key(Modifiers::CTRL, Code::Char(letter))
    }

    /// A key as it's made, held keys and all: a character takes shift into its case.
    pub fn new(mut held: Modifiers, code: Code) -> Key {
        let code = match code {
            Code::Char(c) if held.ctrl => Code::Char(c.to_lowercase().next().unwrap_or(c)),
            Code::Char(c) if held.shift => Code::Char(c.to_uppercase().next().unwrap_or(c)),
            code => code,
        };
        if matches!(code, Code::Char(_)) {
            held.shift = false;
        }
        Key(held, code)
    }

    /// A key as a config may say it: `question_mark` is `?`, `Ctrl+E` is `ctrl+e`, `shift+w` is `W`. None if
    /// there's no such key.
    pub fn parse(said: &str) -> Option<Key> {
        let said = said.trim();
        // The last `+` that has something after it ends what's held: `ctrl++` is ctrl and plus.
        let (with, last) = match said
            .char_indices()
            .rfind(|(n, c)| *c == '+' && *n > 0 && *n + 1 < said.len())
        {
            Some((n, _)) => said.split_at(n + 1),
            None => ("", said),
        };
        let mut held = Modifiers::NONE;
        for word in with.split('+').filter(|w| !w.is_empty()) {
            let on = match word.trim().to_lowercase().as_str() {
                "ctrl" => &mut held.ctrl,
                "alt" => &mut held.alt,
                "shift" => &mut held.shift,
                _ => return None,
            };
            *on = true;
        }
        let lower = last.to_lowercase();
        let mut letters = last.chars();
        let code = match (letters.next(), letters.next()) {
            (Some(c), None) => Code::Char(c),
            _ => NAMED
                .iter()
                .chain(&ALSO)
                .find(|(name, _)| *name == lower)
                .map(|(_, code)| *code)
                .or_else(|| {
                    let n: u8 = lower.strip_prefix('f')?.parse().ok()?;
                    (1..=24).contains(&n).then_some(Code::F(n))
                })?,
        };
        Some(Key::new(held, code))
    }

    /// What it types, if it's a character on its own.
    pub fn typed(self) -> Option<char> {
        match self {
            Key(
                Modifiers {
                    ctrl: false,
                    alt: false,
                    ..
                },
                Code::Char(c),
            ) => Some(c),
            Key(Modifiers::NONE, Code::Space) => Some(' '),
            _ => None,
        }
    }
}

/// As a config says it, plainly: `ctrl+alt+shift+tab`, `W`, `f2`.
impl std::fmt::Display for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Key(held, code) = *self;
        for (on, word) in [(held.ctrl, "ctrl+"), (held.alt, "alt+"), (held.shift, "shift+")] {
            if on {
                f.write_str(word)?;
            }
        }
        match code {
            Code::Char(c) => write!(f, "{c}"),
            Code::F(n) => write!(f, "f{n}"),
            code => f.write_str(NAMED.iter().find(|(_, c)| *c == code).map_or("", |(name, _)| name)),
        }
    }
}

/// Keys that mean the same everywhere, so nothing can be moved to them.
const FIXED: [Key; 18] = [
    Key::ESCAPE,
    Key::BACKSPACE,
    Key::ENTER,
    Key::TAB,
    Key::BACK_TAB,
    Key::UP,
    Key::DOWN,
    Key::LEFT,
    Key::RIGHT,
    Key::PAGE_UP,
    Key::PAGE_DOWN,
    Key::HOME,
    Key::END,
    Key::ctrl('c'),
    Key::ctrl('p'),
    Key::ctrl('q'),
    Key::ctrl('s'),
    Key::SPACE,
];

/// Which keys do what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keymap {
    keys: BTreeMap<Action, Vec<Key>>,
    /// What a config gives an action that isn't a key.
    unread: Vec<(Action, String)>,
}

impl Keymap {
    /// The keys as your config has them.
    pub fn configured(config: &Config) -> Keymap {
        let yours = config.value(Setting::Keys).as_map();
        let mut unread = Vec::new();
        let mut keys = BTreeMap::new();
        for &action in Action::ALL {
            let said = yours.and_then(|m| m.get(action.id())).and_then(|v| v.as_str());
            let names: Vec<&str> = match said {
                Some(said) if said.trim() == "," => vec![","],
                Some(said) => said.split(',').filter(|k| !k.trim().is_empty()).collect(),
                None => action.default().split_whitespace().collect(),
            };
            let mut read = Vec::new();
            for name in names {
                match Key::parse(name) {
                    Some(key) => read.push(key),
                    None => unread.push((action, name.trim().to_owned())),
                }
            }
            keys.insert(action, read);
        }
        Keymap { keys, unread }
    }

    /// What a key does, of these.
    pub fn action(&self, key: Key, among: impl Fn(Action) -> bool) -> Option<Action> {
        self.keys
            .iter()
            .find(|(action, keys)| among(**action) && keys.contains(&key))
            .map(|(action, _)| *action)
    }

    /// The key to show for an action.
    pub fn key(&self, action: impl Into<Action>) -> Option<Key> {
        let action = action.into();
        self.keys.get(&action).and_then(|keys| keys.first()).copied()
    }

    /// What may not work as your config means it to.
    pub fn problems(&self, config: &Config) -> Vec<String> {
        let Some(yours) = config.value(Setting::Keys).as_map() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (action, keys) in &self.keys {
            for key in keys.iter().filter(|k| FIXED.contains(k)) {
                out.push(format!(
                    "keys: {}: the TUI uses {key} itself, so it may not work",
                    action.id()
                ));
            }
        }
        for (action, key) in &self.unread {
            out.push(format!(
                "keys: {}: there's no key {key}; say it like s, W, ctrl+e, or f2",
                action.id()
            ));
        }
        let known: Vec<&str> = Action::ALL.iter().map(|a| a.id()).collect();
        let unknown = yours.unknown_keys(&known);
        if !unknown.is_empty() {
            let name = crate::NAME;
            let what = if unknown.len() == 1 {
                "isn't an action"
            } else {
                "aren't actions"
            };
            out.push(format!(
                "keys: {} {what}; `{name} config --keys` lists them",
                unknown.join(", ")
            ));
        }
        let mut by_key: BTreeMap<Key, Vec<&str>> = BTreeMap::new();
        for (action, keys) in &self.keys {
            keys.iter()
                .for_each(|k| by_key.entry(*k).or_default().push(action.id()));
        }
        for (key, actions) in by_key.iter().filter(|(_, a)| a.len() > 1) {
            out.push(format!(
                "keys: {key} is given to {}; only one will work",
                actions.join(" and ")
            ));
        }
        out
    }
}

/// The key to show for an action that nobody moved.
pub fn default_key(action: Action) -> &'static str {
    action.default().split(' ').next().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn normal(said: &str) -> Option<String> {
        Key::parse(said).map(|k| k.to_string())
    }

    #[test]
    fn keys_go_by_any_of_their_names() {
        for (said, key) in [
            ("question_mark", "?"),
            ("Ctrl+E", "ctrl+e"),
            ("ctrl+plus", "ctrl++"),
            ("+", "+"),
            ("W", "W"),
            ("F2", "f2"),
            ("ctrl++", "ctrl++"),
            ("shift+w", "W"),
            ("shift+Ctrl+E", "ctrl+e"),
            ("shift+ctrl+Left", "ctrl+shift+left"),
            ("alt+shift+e", "alt+E"),
            ("Space", "space"),
            ("Esc", "escape"),
        ] {
            assert_eq!(normal(said).as_deref(), Some(key), "{said}");
            assert_eq!(normal(key).as_deref(), Some(key), "{key}");
        }
        assert_eq!(Key::parse("shift+tab"), Some(Key::BACK_TAB));
        assert_eq!(Key::parse("ctrl+s"), Some(Key::ctrl('s')));
        assert_eq!(
            (
                Key::parse("W").and_then(Key::typed),
                Key::SPACE.typed(),
                Key::UP.typed()
            ),
            (Some('W'), Some(' '), None)
        );
    }

    #[test]
    fn some_keys_arent() {
        for said in ["hyper+w", "f0", "f25", "ww", "ctrl+", "pgup", "ctrl+ctrll+e"] {
            assert_eq!(normal(said), None, "{said}");
        }
        assert!(
            Action::ALL
                .iter()
                .flat_map(|a| a.default().split_whitespace())
                .all(|k| normal(k).as_deref() == Some(k))
        );
    }

    #[test]
    fn nothing_clashes_to_begin_with() {
        let keys: Vec<Key> = Action::ALL
            .iter()
            .flat_map(|a| a.default().split_whitespace())
            .filter_map(Key::parse)
            .collect();
        let mut once = keys.clone();
        once.sort_unstable();
        once.dedup();
        assert_eq!(once.len(), keys.len());
        assert!(!keys.iter().any(|k| FIXED.contains(k)));
    }
}
