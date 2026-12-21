//! What's pressed, by the names that a config has for keys: `ctrl+s`, `shift+tab`, `?`.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

pub use hark_core::keys::{Code, Key, Modifiers};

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
