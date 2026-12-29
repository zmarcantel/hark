//! What's around every screen: its title above, its keys below.

use ratatui::layout::{Position, Rect};

use super::{
    canvas::{Canvas, Hit, cells},
    edit_text::{Mode, Said, Typed},
    keys::{Code, Key, Modifiers, shown},
    state::State,
    theme::Behind,
};
use hark_core::{
    keys::{Action, Edit},
    show::style::Style,
    text::width,
};

/// A key to tell of at the bottom.
#[derive(Debug, Clone, Copy)]
pub enum Tell {
    Do(Action),
    /// Two that do nearly the same, by one name. A click does the first.
    Either(Action, Action, &'static str),
    Key(Key, &'static str),
    /// What's typed for something, where that isn't one key.
    Typed(&'static str, &'static str),
}

/// What an editor with modes has at the bottom.
pub struct Modes<'t> {
    pub mode: Mode,
    /// What's typed so far of a command.
    pub half: String,
    pub said: Option<&'t Said>,
}

/// The keys for changing an item, that there's room to tell of.
pub const EDITS: [Tell; 5] = [
    Tell::Do(Action::Edit(Edit::Status)),
    Tell::Do(Action::Edit(Edit::New)),
    Tell::Either(Action::Edit(Edit::Body), Action::Edit(Edit::InEditor), "Edit"),
    Tell::Do(Action::Edit(Edit::Go)),
    Tell::Do(Action::Edit(Edit::Undo)),
];

/// On any screen with more than one list, or a list beside a text.
pub const NEXT_LIST: Tell = Tell::Key(Key::TAB, "Next list");

/// Draw them, and give back the room between.
pub fn frame(state: &State, canvas: &mut Canvas<'_>, title: &str, about: &str, tell: &[Tell]) -> Rect {
    frame_in(state, canvas, title, about, tell, None)
}

/// The same, with the mode the keys are in, if there are any, in the corner at the bottom right. There what's typed
/// of a command is beside it, and not the palette's key, which means something else to such an editor.
pub fn frame_in(
    state: &State,
    canvas: &mut Canvas<'_>,
    title: &str,
    about: &str,
    tell: &[Tell],
    modes: Option<&Modes<'_>>,
) -> Rect {
    let (all, theme) = (canvas.area(), canvas.theme);
    let top = Rect { height: 1, ..all };
    canvas.blank(top, Behind::Bar);
    let name = format!(" {} ", hark_core::NAME);
    let used = canvas.text(top.x, top.y, top.width, &name, theme.chosen());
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
    let titled = x + canvas.text(x, top.y, top.right().saturating_sub(x), &said, theme.heading(false));
    if let Some((commits, items)) = state.ahead {
        let news = format!("main: {commits} ahead, {} ", hark_core::text::count(items, "item"));
        let x = top.right().saturating_sub(cells(width(&news)));
        if x > titled + 1 {
            canvas.text(x, top.y, top.width, &news, theme.text());
        }
    }

    let bottom = Rect {
        y: all.bottom().saturating_sub(1),
        height: 1,
        ..all
    };
    canvas.blank(bottom, Behind::Bar);
    let one = |canvas: &mut Canvas<'_>, x: u16, key: &str, what: &str, hit: Option<Hit>| {
        let room = bottom.right().saturating_sub(x);
        let used = canvas.text(x, bottom.y, room, key, theme.chosen());
        let more = canvas.text(
            x + used,
            bottom.y,
            room.saturating_sub(used),
            &format!(" {what}"),
            theme.text(),
        );
        if let Some(hit) = hit {
            let width = used + more;
            canvas.hit(Rect { x, width, ..bottom }, hit);
        }
        used + more
    };
    let palette = "^p commands";
    // Room for the longest mode, so that nothing moves when it changes.
    let corner = modes.map_or(0, |_| {
        Mode::ALL.iter().map(|m| cells(m.word().len())).max().unwrap_or(0) + 3
    });
    if let Some(Modes { mode, half, .. }) = modes {
        let said = format!(" {} ", mode.word());
        let x = bottom.right().saturating_sub(cells(said.len()));
        canvas.text(x, bottom.y, bottom.width, &said, theme.choice(true, true, false));
        // The end of it, if it's long.
        let extra = half.chars().count().saturating_sub(palette.len());
        let half: String = half.chars().skip(extra).collect();
        let x = bottom.right().saturating_sub(corner + cells(width(&half)));
        canvas.text(x, bottom.y, corner, &half, theme.heading(false));
    }
    let told: Vec<(String, &str, Option<Hit>)> = tell
        .iter()
        .map(|tell| match tell {
            Tell::Do(action) => (state.key_for(*action), action.title(), Some(Hit::Do(*action))),
            Tell::Either(one, other, what) => {
                let keys = [one, other].map(|a| state.key_for(*a));
                let keys = hark_core::text::join(keys.iter().filter(|k| !k.is_empty()), "/");
                (keys, *what, Some(Hit::Do(*one)))
            }
            Tell::Key(key, what) => (shown(Some(*key)), *what, Some(Hit::Key(*key))),
            Tell::Typed(typed, what) => ((*typed).to_owned(), *what, None),
        })
        .filter(|(key, ..)| !key.is_empty())
        .collect();
    let wide: usize = told.iter().map(|(key, what, _)| width(key) + width(what) + 3).sum();
    // The palette is told of on every screen, and among the keys, so it's the first to go when there isn't room.
    let end = bottom.right().saturating_sub(cells(palette.len()) + 1 + corner);
    let fits = wide <= usize::from(end.saturating_sub(bottom.x));
    let end = if modes.is_some() || fits { end } else { bottom.right() };
    if modes.is_none() && fits {
        one(
            canvas,
            end,
            "^p",
            "commands",
            Some(Hit::Key(Key(Modifiers::CTRL, Code::Char('p')))),
        );
    }
    if let Some(said) = modes.and_then(|m| m.said) {
        let (said, style) = match said {
            Said::Refused(what) => (format!("!! UNSUPPORTED: {what} !!"), theme.drawn(Style::WRONG)),
            Said::Told(what) => (what.clone(), theme.heading(false)),
        };
        let room = end.saturating_sub(bottom.x + 1);
        let said = hark_core::text::fit(&said, usize::from(room));
        // In the middle, if what's in the corner leaves room there.
        let wide = cells(width(&said));
        let x = (bottom.x + bottom.width.saturating_sub(wide) / 2).min(end.saturating_sub(wide));
        canvas.text(x, bottom.y, wide, &said, style);
    }
    let mut x = bottom.x + 1;
    let told = if modes.is_some_and(|m| m.said.is_some()) {
        Vec::new()
    } else {
        told
    };
    for (key, what, hit) in told {
        if usize::from(x) + width(&key) + 1 + width(what) + 1 > usize::from(end) {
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

/// A command being typed, over the keys at the bottom, with what it began with.
pub fn prompt(canvas: &mut Canvas<'_>, kind: char, line: &Typed) {
    let (all, theme) = (canvas.area(), canvas.theme);
    let bottom = Rect {
        y: all.bottom().saturating_sub(1),
        height: 1,
        ..all
    };
    canvas.blank(bottom, Behind::Bar);
    let style = theme.heading(false);
    let typed = format!("{kind}{}", line.text());
    let cursor = width(line.before_cursor()) + 1;
    // The part with the cursor in it, if there isn't room for all.
    let hidden = (cursor + 1).saturating_sub(usize::from(bottom.width));
    let mut at = 0;
    let shown: String = typed
        .chars()
        .skip_while(|c| {
            let skip = at < hidden;
            at += width(c.encode_utf8(&mut [0; 4]));
            skip
        })
        .collect();
    canvas.text(bottom.x, bottom.y, bottom.width, &shown, style);
    canvas.typing = Some(Position {
        x: bottom.x + cells(cursor - hidden),
        y: bottom.y,
    });
}
