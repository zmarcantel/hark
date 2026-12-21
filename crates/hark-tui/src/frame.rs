//! What's around every screen: its title above, its keys below.

use ratatui::{layout::Rect, style::Style as Drawn};

use super::{
    canvas::{Canvas, Hit, cells},
    keys::{Code, Key, Modifiers, shown},
    state::State,
};
use hark_core::{
    keys::{Action, Edit},
    text::width,
};

/// A key to tell of at the bottom.
#[derive(Debug, Clone, Copy)]
pub enum Tell {
    Do(Action),
    Key(Key, &'static str),
}

/// The keys for changing an item, that there's room to tell of.
pub const EDITS: [Tell; 6] = [
    Tell::Do(Action::Edit(Edit::Status)),
    Tell::Do(Action::Edit(Edit::New)),
    Tell::Do(Action::Edit(Edit::Body)),
    Tell::Do(Action::Edit(Edit::InEditor)),
    Tell::Do(Action::Edit(Edit::Go)),
    Tell::Do(Action::Edit(Edit::Undo)),
];

/// Draw them, and give back the room between.
pub fn frame(state: &State, canvas: &mut Canvas<'_>, title: &str, about: &str, tell: &[Tell]) -> Rect {
    let (all, theme) = (canvas.area(), canvas.theme);
    let top = Rect { height: 1, ..all };
    canvas.blank(top, theme.bar);
    let name = format!(" {} ", hark_core::NAME);
    let used = canvas.text(top.x, top.y, top.width, &name, theme.strong(theme.accent).bg(theme.bar));
    let about = if about.is_empty() {
        String::new()
    } else {
        format!(" — {about}")
    };
    let said = hark_core::text::fit(
        &format!("{title}{about}"),
        usize::from(top.width.saturating_sub(used + 1)),
    );
    // In the middle, if there's room to the left of it for the name.
    let x = (top.x + top.width.saturating_sub(cells(width(&said))) / 2).max(top.x + used);
    canvas.text(
        x,
        top.y,
        top.right().saturating_sub(x),
        &said,
        theme.strong(theme.text).bg(theme.bar),
    );

    let bottom = Rect {
        y: all.bottom().saturating_sub(1),
        height: 1,
        ..all
    };
    canvas.blank(bottom, theme.bar);
    let one = |canvas: &mut Canvas<'_>, x: u16, key: &str, what: &str, hit: Hit| {
        let room = bottom.right().saturating_sub(x);
        let used = canvas.text(x, bottom.y, room, key, theme.strong(theme.accent).bg(theme.bar));
        let more = canvas.text(
            x + used,
            bottom.y,
            room.saturating_sub(used),
            &format!(" {what}"),
            Drawn::new().fg(theme.text).bg(theme.bar),
        );
        canvas.hit(
            Rect {
                x,
                width: used + more,
                ..bottom
            },
            hit,
        );
        used + more
    };
    let palette = "^p commands";
    let end = bottom.right().saturating_sub(cells(palette.len()) + 1);
    one(
        canvas,
        end,
        "^p",
        "commands",
        Hit::Key(Key(Modifiers::CTRL, Code::Char('p'))),
    );
    let mut x = bottom.x + 1;
    for tell in tell {
        let (key, what, hit) = match tell {
            Tell::Do(action) => (state.key_for(*action), action.title(), Hit::Do(*action)),
            Tell::Key(key, what) => (shown(Some(*key)), *what, Hit::Key(*key)),
        };
        if key.is_empty() {
            continue;
        }
        if usize::from(x) + width(&key) + 1 + width(what) + 1 >= usize::from(end) {
            break;
        }
        x += one(canvas, x, &key, what, hit) + 2;
    }
    Rect {
        y: all.y + 1,
        height: all.height.saturating_sub(2),
        ..all
    }
}
