//! Dialogs: a line of text, a choice from a list, yes or no, a search, people, and things to read.
//!
//! Each acts through a function given to it, which says whether it could: a dialog stays open, with what
//! was typed, until it can.

use ratatui::layout::Rect;

use super::{
    canvas::{Canvas, Hit, cells, scrolled},
    edit_text::Typed,
    item::ItemScreen,
    jobs::{Found, Work},
    keys::{Code, EVERY_KEY, Key, Modifiers},
    list::List,
    markdown::Page,
    parts::Choice,
    state::{Layer, Message, MessageLevel, State, Step, Wheel},
    theme::{Behind, Drawn},
};
use hark_core::{
    format::item::{Handle, ItemId},
    history::shown,
    keys::{Action, Global},
    people::ME,
    plan::query::completions,
    plan::report::{self, Problem},
    plan::workload::workload,
    show,
    show::style::{Line, Style},
    text,
};

const WIDE: u16 = 80;

/// Lines of text one under another, broken to fit; gives back how many there were.
fn said(canvas: &mut Canvas<'_>, area: Rect, lines: impl IntoIterator<Item = Line>, style: Drawn) -> u16 {
    let mut used = 0;
    for line in lines {
        let rest = Rect {
            y: area.y + used,
            height: area.height.saturating_sub(used),
            ..area
        };
        used += canvas.paragraph(rest, line, style).max(u16::from(rest.height > 0));
    }
    used
}

fn high(lines: &[Line], wide: u16) -> u16 {
    cells(lines.iter().map(|l| l.clone().wrapped(wide.into()).len().max(1)).sum())
}

fn lines_of(text: &str) -> Vec<Line> {
    text.lines().map(Line::plain).collect()
}

mod ask;
type Accept<T> = Box<dyn FnMut(&mut State, T) -> bool>;

mod choices;
mod confirm;
mod palette;
mod people;
mod pick;
mod problems;
mod reading;
mod search;

pub use ask::Ask;
pub use choices::Choices;
pub use confirm::{Confirm, Leaving};
pub use palette::Palette;
pub use people::{Choose, people_like};
pub use pick::Pick;
pub use problems::Problems;
pub use reading::Reading;
pub use search::Search;
