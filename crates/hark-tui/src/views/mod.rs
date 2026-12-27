//! The main screen's views. Each draws the plan its own way, through the root and filters they share.

mod browse;
mod coverage;
mod decisions;
mod gantt;
mod now;
mod outline;
mod stack;
mod told;

pub use browse::Browse;
pub use coverage::Coverage;
pub use decisions::Decisions;
pub use gantt::Gantt;
pub use now::{Mine, Now};
pub use outline::Outline;
use ratatui::layout::Rect;
pub use stack::Stack;
pub use told::Told;

use super::{
    canvas::{Canvas, Hit},
    jobs::Found,
    keys::Key,
    state::{State, Wheel},
};
use hark_core::{
    format::item::ItemId,
    plan::{Item, Plan},
    show::style::{Line, Style},
};

pub trait View {
    /// Make it again from the plan and filters as they are now.
    fn refresh(&mut self, state: &mut State);

    fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>, area: Rect);

    /// Whether the key meant something to it.
    fn key(&mut self, state: &mut State, key: Key) -> bool;

    fn click(&mut self, state: &mut State, hit: &Hit);

    fn wheel(&mut self, state: &mut State, down: bool, at: Wheel);

    /// Something worked out in the background, perhaps for it.
    fn arrived(&mut self, _core: &mut State, _found: &Found) {}

    fn current(&self, state: &State) -> Option<ItemId>;

    /// Whether tab goes from one list to another.
    fn has_lists(&self) -> bool {
        false
    }
}

/// How many wait for a decision, if any do.
fn holds_up(waiting: usize) -> Option<Line> {
    (waiting > 0).then(|| Line::styled(Style::WARNING, format!("holds up {waiting}")))
}

/// Where an item sits, for the side of its row.
fn inside(plan: &Plan, item: &Item) -> Line {
    plan.parent(item)
        .map_or_else(Line::default, |p| Line::dim(format!("in {} {}", p.id, p.shown())))
}

/// The room on either side of a divider.
pub fn split(area: Rect, left: u16) -> (Rect, u16, Rect) {
    let left = left.min(area.width);
    let at = area.x + left;
    let right = Rect {
        x: (at + 1).min(area.right()),
        width: area.width.saturating_sub(left + 1),
        ..area
    };
    (Rect { width: left, ..area }, at, right)
}

/// Room for a text with lists beside it where there's enough, else below it.
pub fn text_and_side(canvas: &mut Canvas<'_>, body: Rect) -> (Rect, Rect) {
    let (words, side) = if body.width >= 90 {
        let side = (body.width / 3).max(40);
        let (left, at, right) = split(body, body.width - side - 1);
        canvas.divider(at, body);
        (left, right)
    } else {
        let high = body.height * 3 / 5;
        let line = Rect {
            y: body.y + high,
            height: 1,
            ..body
        };
        canvas.text(
            line.x,
            line.y,
            line.width,
            &"─".repeat(line.width.into()),
            canvas.theme.lined(),
        );
        (
            Rect { height: high, ..body },
            Rect {
                y: line.y + 1,
                height: body.height.saturating_sub(high + 1),
                ..body
            },
        )
    };
    let words = Rect {
        x: words.x + 1,
        y: words.y + 1,
        width: words.width.saturating_sub(1),
        height: words.height.saturating_sub(1),
    };
    (words, side)
}
