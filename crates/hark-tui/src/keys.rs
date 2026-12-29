//! What's pressed, by the names that a config has for keys: `ctrl+s`, `shift+tab`, `?`.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use hark_core::keys::{Action, Detail, Edit, Global, Look};
pub use hark_core::keys::{Code, Key, Modifiers};
use hark_core::text;

/// The key pressed; None for one let go, or one that's nothing by itself.
pub fn pressed(event: &KeyEvent) -> Option<Key> {
    if event.kind == KeyEventKind::Release {
        return None;
    }
    let with = event.modifiers;
    let mut held = Modifiers {
        ctrl: with.contains(KeyModifiers::CONTROL),
        alt: with.contains(KeyModifiers::ALT),
        shift: with.contains(KeyModifiers::SHIFT),
    };
    let code = match event.code {
        KeyCode::Char(' ') => Code::Space,
        KeyCode::Char(c) => Code::Char(c),
        KeyCode::BackTab => {
            held.shift = true;
            Code::Tab
        }
        KeyCode::Esc => Code::Escape,
        KeyCode::F(n) => Code::F(n),
        KeyCode::Backspace => Code::Backspace,
        KeyCode::Enter => Code::Enter,
        KeyCode::Left => Code::Left,
        KeyCode::Right => Code::Right,
        KeyCode::Up => Code::Up,
        KeyCode::Down => Code::Down,
        KeyCode::Home => Code::Home,
        KeyCode::End => Code::End,
        KeyCode::PageUp => Code::PageUp,
        KeyCode::PageDown => Code::PageDown,
        KeyCode::Tab => Code::Tab,
        KeyCode::Delete => Code::Delete,
        KeyCode::Insert => Code::Insert,
        _ => return None,
    };
    // A character's case says whether shift is down.
    if let Code::Char(c) = code
        && !held.ctrl
    {
        return Some(Key(Modifiers { shift: false, ..held }, Code::Char(c)));
    }
    Some(Key::new(held, code))
}

/// How a key is shown: short, and as it's typed.
pub fn shown(key: Option<Key>) -> String {
    match key {
        None => String::new(),
        Some(Key::ESCAPE) => "esc".to_owned(),
        Some(Key::BACKSPACE) => "⌫".to_owned(),
        Some(key) => key.to_string().replace("ctrl+", "^").replace("shift+", "⇧"),
    }
}

/// What's pressed to do something.
#[derive(Debug, Clone, Copy)]
pub enum Pressed {
    /// A key for each of these, which a config can change.
    For(&'static [Action]),
    /// A letter for each of these, after this one's key; and a config can give each a key of its own.
    After(Look, &'static [(char, Action)]),
    /// Always this.
    Always(&'static str),
}

impl Pressed {
    /// As it's shown, by the key that each action has: both of two, and more as the first to the last.
    pub fn said(self, key: impl Fn(Action) -> String) -> String {
        match self {
            Pressed::Always(said) => said.to_owned(),
            Pressed::After(first, letters) => {
                let letters = letters.iter().map(|(letter, _)| letter.to_string());
                format!("{} then {}", key(first.into()), text::join(letters, " "))
            }
            Pressed::For([first, .., last]) if self.actions().len() > 2 => format!("{} – {}", key(*first), key(*last)),
            Pressed::For(actions) => actions.iter().map(|a| key(*a)).collect::<Vec<_>>().join(" / "),
        }
    }

    pub fn actions(self) -> Vec<Action> {
        match self {
            Pressed::For(actions) => actions.to_vec(),
            Pressed::After(_, letters) => letters.iter().map(|(_, action)| *action).collect(),
            Pressed::Always(_) => Vec::new(),
        }
    }
}

/// Every key and what it does, by where: the terminal UI's panel of them, and the guide's page.
pub const EVERY_KEY: &[(&str, &[(Pressed, &str)])] = &[
    (
        "Views",
        &[
            (
                Pressed::For(&[
                    Action::Look(Look::ForMe),
                    Action::Look(Look::Now),
                    Action::Look(Look::Outline),
                    Action::Look(Look::Browse),
                    Action::Look(Look::Waiting),
                    Action::Look(Look::Gantt),
                    Action::Look(Look::Decisions),
                ]),
                "For me, Now, Outline, Browse, Waiting, Gantt, Decisions",
            ),
            (
                Pressed::For(&[Action::Look(Look::Pages)]),
                "choose a page by its letter",
            ),
            (
                Pressed::After(
                    Look::Pages,
                    &[
                        ('c', Action::Look(Look::CatchUp)),
                        ('s', Action::Look(Look::Standup)),
                        ('k', Action::Look(Look::Stack)),
                        ('v', Action::Look(Look::Coverage)),
                    ],
                ),
                "Catch-up, Standup, Stack, Coverage; escape goes back",
            ),
            (Pressed::Always("enter"), "open the selected item"),
            (
                Pressed::For(&[Action::Edit(Edit::Go)]),
                "go to an item by its id, like :5A23",
            ),
            (
                Pressed::For(&[Action::Look(Look::Search)]),
                "search: every view shows only what matches",
            ),
            (
                Pressed::Always("ctrl+p"),
                "commands: people, teams, git hooks, archive, renumber, stale work",
            ),
            (
                Pressed::For(&[Action::Look(Look::RootHere), Action::Look(Look::WholePlan)]),
                "show only what's under the selected item / the whole plan",
            ),
            (
                Pressed::For(&[Action::Look(Look::Team)]),
                "show only what a team has: yours, or any there is",
            ),
            (
                Pressed::For(&[Action::Look(Look::HideDone)]),
                "hide or show finished items",
            ),
            (
                Pressed::For(&[Action::Look(Look::FoldDone)]),
                "Outline: fold or open every finished branch",
            ),
            (
                Pressed::Always("space ← →"),
                "Outline: fold or open a branch; shift with space: all that's under it",
            ),
            (
                Pressed::For(&[Action::Look(Look::Workers)]),
                "Gantt: how many people there are, for the schedule",
            ),
            (
                Pressed::For(&[Action::Look(Look::ZoomIn), Action::Look(Look::ZoomOut)]),
                "Gantt: zoom in or out",
            ),
            (Pressed::Always("tab"), "the next list on the screen"),
        ],
    ),
    (
        "Changes",
        &[
            (Pressed::For(&[Action::Edit(Edit::Status)]), "status"),
            (
                Pressed::For(&[Action::Edit(Edit::New)]),
                "new item, under the selected one",
            ),
            (
                Pressed::For(&[Action::Edit(Edit::NewTop)]),
                "new item, at the top: under nothing",
            ),
            (
                Pressed::For(&[Action::Edit(Edit::Undo), Action::Edit(Edit::Redo)]),
                "undo / redo a change; on an item's page, only its own. Not people, git hooks, archive, or renumber",
            ),
            (
                Pressed::For(&[Action::Edit(Edit::Body)]),
                "edit the body here, or as tui.editor says",
            ),
            (
                Pressed::For(&[Action::Edit(Edit::InEditor)]),
                "edit the whole file in your own editor: $VISUAL, or $EDITOR",
            ),
            (Pressed::For(&[Action::Edit(Edit::Title)]), "title"),
            (Pressed::For(&[Action::Edit(Edit::Drop)]), "drop, saying why"),
            (
                Pressed::For(&[Action::Edit(Edit::Duplicate)]),
                "drop, as a duplicate of another item",
            ),
            (Pressed::For(&[Action::Edit(Edit::Move)]), "move under another item"),
            (
                Pressed::For(&[Action::Edit(Edit::Require), Action::Edit(Edit::Unrequire)]),
                "add / remove a requirement",
            ),
            (Pressed::For(&[Action::Edit(Edit::Impact)]), "impact, from XS to XL"),
            (
                Pressed::For(&[Action::Edit(Edit::Estimate)]),
                "estimate: 3d, 3d/1d, or /4h",
            ),
            (Pressed::For(&[Action::Edit(Edit::Due)]), "due date"),
            (Pressed::For(&[Action::Edit(Edit::Labels)]), "labels"),
            (
                Pressed::For(&[Action::Edit(Edit::Assign)]),
                "assignees, with completion",
            ),
            (
                Pressed::For(&[Action::Edit(Edit::People)]),
                "people: owner, assignees, or watchers; and teams",
            ),
            (
                Pressed::For(&[Action::Edit(Edit::Watch)]),
                "watch or stop watching it yourself",
            ),
            (
                Pressed::For(&[Action::Edit(Edit::Branch)]),
                "make a branch for it, or go to the one it has",
            ),
        ],
    ),
    (
        "On an item",
        &[
            (
                Pressed::For(&[Action::Detail(Detail::Needs), Action::Detail(Detail::Unblocks)]),
                "everything it needs / everything waiting on it",
            ),
            (
                Pressed::Always("click a link"),
                "open the item or the design doc it points to",
            ),
            (
                Pressed::For(&[Action::Detail(Detail::CopyLink)]),
                "under Requires: copy the link's address, as a click does; enter opens it",
            ),
            (
                Pressed::For(&[Action::Detail(Detail::Contents)]),
                "in a design doc: its contents",
            ),
            (Pressed::Always("escape"), "back"),
        ],
    ),
    (
        "Anywhere",
        &[
            (Pressed::For(&[Action::Global(Global::Keys)]), "every key there is"),
            (
                Pressed::For(&[Action::Global(Global::Problems)]),
                "problems check found: errors and warnings",
            ),
            (
                Pressed::For(&[Action::Global(Global::Messages)]),
                "every message so far, newest first",
            ),
            (
                Pressed::For(&[Action::Global(Global::Dismiss)]),
                "dismiss the message; errors stay until you do",
            ),
            (Pressed::For(&[Action::Global(Global::Quit)]), "quit"),
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_the_names_a_config_has_for_them() {
        use KeyModifiers as M;
        for (code, with, name) in [
            (KeyCode::Char('s'), M::NONE, "s"),
            (KeyCode::Char('S'), M::SHIFT, "S"),
            (KeyCode::Char('s'), M::CONTROL, "ctrl+s"),
            (KeyCode::Char('?'), M::SHIFT, "?"),
            (KeyCode::BackTab, M::SHIFT, "shift+tab"),
            (KeyCode::BackTab, M::NONE, "shift+tab"),
            (KeyCode::PageUp, M::NONE, "pageup"),
            (KeyCode::Left, M::CONTROL | M::SHIFT, "ctrl+shift+left"),
            (KeyCode::F(2), M::NONE, "f2"),
        ] {
            assert_eq!(pressed(&KeyEvent::new(code, with)), Key::parse(name), "{name}");
        }
    }
}
