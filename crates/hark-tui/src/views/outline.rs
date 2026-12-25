//! The tree, in order. A branch folds; what's under it is made when it opens.

use std::collections::HashSet;

use ratatui::layout::Rect;

use super::View;
use crate::{
    canvas::{Canvas, Hit},
    item::ItemScreen,
    keys::{Code, Key, Modifiers},
    list::List,
    state::{State, Wheel},
};
use hark_core::{
    format::item::ItemId,
    keys::Edit,
    plan::{Item, Row},
    show::render::{self, Beside},
    show::style::{Line, Style},
    text,
};

/// Up to this many items, every branch starts open, and stays as you leave it; past it they start folded,
/// but for the way to the item you were on.
const OPEN_LIMIT: usize = 2000;

/// Put items on what's still to be laid out, the first on top.
fn add<'p>(stack: &mut Vec<(&'p Item, Vec<bool>)>, items: Vec<&'p Item>, above: &[bool]) {
    let end = items.len().saturating_sub(1);
    stack.extend(
        items
            .into_iter()
            .enumerate()
            .rev()
            .map(|(n, i)| (i, above.iter().copied().chain([n < end]).collect())),
    );
}

/// How a row hangs from those above it.
#[derive(Debug, Clone, Default)]
struct Hanging {
    /// For each level above it, whether something comes after on that level.
    more: Vec<bool>,
    open: Option<bool>,
}

#[derive(Default)]
pub struct Outline {
    list: List<ItemId>,
    hanging: Vec<Hanging>,
    /// Folded by you, in a plan that starts open.
    folded: HashSet<ItemId>,
    /// Opened by you, in one that starts folded.
    opened: HashSet<ItemId>,
    starts_folded: bool,
    /// Whether a finished branch starts folded, as it was at the last refresh: None before the first.
    fold_done: Option<bool>,
    /// What's open, or has open work under it: a dropped item can, and that's never folded away.
    unfinished: HashSet<Row>,
    /// What's shown: None for everything.
    shown: Option<HashSet<Row>>,
}

impl Outline {
    /// What you've said of it, else how it starts: folded in a big plan, or if it's finished and those fold.
    fn is_open(&self, item: &Item) -> bool {
        if self.opened.contains(&item.id) {
            true
        } else if self.folded.contains(&item.id) {
            false
        } else {
            !self.starts_folded && !(self.fold_done == Some(true) && !self.unfinished.contains(&item.row))
        }
    }

    fn lay_out(&mut self, state: &State) {
        let (plan, root) = (state.plan(), state.root_item());
        let shows = |i: &Item| self.shown.as_ref().is_none_or(|s| s.contains(&i.row));
        let mut keys = Vec::new();
        let mut hanging = Vec::new();
        let mut seen = HashSet::new();
        let top: Vec<&Item> = root.map_or_else(|| plan.roots_in_order().collect(), |r| vec![r]);
        let was = self.list.chosen().and_then(|id| plan.get(id));
        let mut stack: Vec<(&Item, Vec<bool>)> = Vec::new();
        add(&mut stack, top.into_iter().filter(|i| shows(i)).collect(), &[]);
        while let Some((item, more)) = stack.pop() {
            if !seen.insert(item.row) {
                continue;
            }
            let open = plan.children(item).any(shows).then(|| self.is_open(item));
            if open == Some(true) {
                add(
                    &mut stack,
                    plan.children_in_order(item).filter(|i| shows(i)).collect(),
                    &more,
                );
            }
            keys.push(item.id.clone());
            hanging.push(Hanging { more, open });
        }
        // Folded away, the cursor goes to the nearest above it that's still there. What a search or a setting hides
        // now has gone, and it's what comes after it that's next to look at.
        let above = was.filter(|w| shows(w) && !keys.contains(&w.id)).and_then(|w| {
            plan.ancestors(w)
                .into_iter()
                .find_map(|a| keys.iter().position(|k| *k == a.id))
        });
        self.list
            .set_wanted(keys, |id| plan.get(id).is_some_and(|i| state.is_shown(i)));
        if let Some(row) = above {
            self.list.go_to(row);
        }
        self.hanging = hanging;
    }

    /// Fold or open the branch the cursor is on.
    fn turn(&mut self, state: &State, open: Option<bool>) {
        let Some(id) = self.list.chosen().cloned() else {
            return;
        };
        let Some(now) = self.hanging.get(self.list.cursor()).and_then(|h| h.open) else {
            return;
        };
        self.set_open(id, open.unwrap_or(!now));
        self.lay_out(state);
    }

    fn set_open(&mut self, id: ItemId, open: bool) {
        if open {
            self.folded.remove(&id);
            self.opened.insert(id);
        } else {
            self.opened.remove(&id);
            self.folded.insert(id);
        }
    }

    /// Everything under the cursor's branch too.
    fn turn_all(&mut self, state: &State) {
        let Some(item) = self.list.chosen().and_then(|i| state.plan().get(i)) else {
            return;
        };
        let open = !self.is_open(item);
        let under = state
            .plan()
            .descendants(item)
            .into_iter()
            .chain([item.row])
            .filter_map(|r| state.plan().at(r));
        for id in under
            .filter(|i| i.has_children())
            .map(|i| i.id.clone())
            .collect::<Vec<_>>()
        {
            self.set_open(id, open);
        }
        self.lay_out(state);
    }

    fn level(&self, row: usize) -> usize {
        self.hanging.get(row).map_or(0, |h| h.more.len())
    }

    /// To the nearest row up or down that's `by` levels above, or on the same one.
    fn step_level(&mut self, down: bool, by: usize) {
        let (at, level) = (self.list.cursor(), self.level(self.list.cursor()).saturating_sub(by));
        let found = if down {
            (at + 1..self.list.len())
                .take_while(|n| self.level(*n) >= level)
                .find(|n| self.level(*n) == level)
        } else {
            (0..at)
                .rev()
                .take_while(|n| self.level(*n) >= level)
                .find(|n| self.level(*n) == level)
        };
        if let Some(row) = found {
            self.list.go_to(row);
        }
    }
}

impl View for Outline {
    fn refresh(&mut self, state: &mut State) {
        let plan = state.plan().clone();
        // A parent stays while anything under it shows, so that a match keeps its place.
        self.shown = (!state.shows_everything())
            .then(|| plan.with_ancestors(plan.items().filter(|i| state.is_shown(i)).map(|i| i.row), |_| true));
        self.starts_folded = self.shown.as_ref().map_or(plan.len(), HashSet::len) > OPEN_LIMIT;
        // Turned, it's as it says for every finished branch again: what you'd opened or folded of those is
        // forgotten, and the cursor's way isn't kept open.
        let turned = self.fold_done.is_some_and(|was| was != state.fold_done);
        if turned {
            for item in plan.items().filter(|i| !i.is_open()) {
                self.opened.remove(&item.id);
                self.folded.remove(&item.id);
            }
        }
        self.fold_done = Some(state.fold_done);
        self.unfinished = if state.fold_done {
            plan.with_ancestors(plan.items().filter(|i| i.is_open()).map(|i| i.row), |_| true)
        } else {
            HashSet::new()
        };
        if (self.starts_folded || state.fold_done)
            && !turned
            && let Some(here) = self.list.chosen().and_then(|i| plan.get(i))
        {
            self.opened
                .extend(plan.ancestors(here).into_iter().map(|a| a.id.clone()));
        }
        if self.starts_folded
            && let Some(root) = state.root.clone()
        {
            self.opened.insert(root);
        }
        self.lay_out(state);
    }

    fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>, area: Rect) {
        let plan = &state.plan();
        let hanging = &self.hanging;
        self.list.draw(canvas, area, 0, true, |n, id, width| {
            let (Some(item), Some(hung)) = (plan.get(id), hanging.get(n)) else {
                return Line::default();
            };
            let mut lead = String::from(" ");
            if let Some((own, above)) = hung.more.split_last()
                && !above.is_empty()
            {
                above
                    .iter()
                    .skip(1)
                    .for_each(|more| lead.push_str(if *more { "│  " } else { "   " }));
                lead.push_str(if *own { "├─ " } else { "└─ " });
            }
            let arrow = match hung.open {
                Some(true) => "▾ ",
                Some(false) => "▸ ",
                None => "  ",
            };
            let lead = Line::dim(lead).with(Style::PLAIN, arrow);
            let progress = plan.progress(item);
            let elsewhere = plan.elsewhere(item).map(|e| Line::dim(e.briefly(plan)));
            let marks = (!progress.is_empty()).then(|| Line::dim(progress.to_string()));
            let marks = marks.into_iter().chain(elsewhere).collect();
            let room = width.saturating_sub(lead.width()).max(40);
            lead.join(render::fitted(
                plan,
                item,
                room,
                Beside {
                    marks,
                    plain: true,
                    ..Beside::default()
                },
            ))
        });
        if self.list.is_empty() {
            let rows = Rect {
                x: area.x + 1,
                width: area.width.saturating_sub(2),
                ..area
            };
            canvas.nothing(rows, &nothing(state));
        }
    }

    fn key(&mut self, state: &mut State, key: Key) -> bool {
        match key {
            Key::SPACE => self.turn(state, None),
            Key(Modifiers::SHIFT, Code::Space) => self.turn_all(state),
            Key::RIGHT => self.turn(state, Some(true)),
            Key::LEFT
                if self
                    .hanging
                    .get(self.list.cursor())
                    .is_some_and(|h| h.open == Some(true)) =>
            {
                self.turn(state, Some(false))
            }
            Key::LEFT | Key(Modifiers::SHIFT, Code::Left) => self.step_level(false, 1),
            Key(Modifiers::SHIFT, Code::Right) => self.step_level(true, 1),
            Key(Modifiers::SHIFT, Code::Up) => self.step_level(false, 0),
            Key(Modifiers::SHIFT, Code::Down) => self.step_level(true, 0),
            Key::ENTER => self
                .list
                .chosen()
                .into_iter()
                .for_each(|id| state.open(ItemScreen::new(id))),
            _ => return self.list.moved(key),
        }
        true
    }

    fn click(&mut self, state: &mut State, hit: &Hit) {
        let Hit::Row { row, column, .. } = hit else {
            return;
        };
        let already = self.list.clicked(*row);
        let arrow = 1 + 3 * self.level(*row).saturating_sub(1);
        if (arrow..arrow + 2).contains(column) {
            self.turn(state, None);
        } else if already {
            self.key(state, Key::ENTER);
        }
    }

    fn wheel(&mut self, _: &mut State, down: bool, _: Wheel) {
        self.list.wheel(down);
    }

    fn current(&self, _: &State) -> Option<ItemId> {
        self.list.chosen().cloned()
    }
}

/// Why a view has nothing in it.
pub fn nothing(state: &State) -> String {
    if state.plan().is_empty() {
        let key = state.key_for(Edit::New);
        format!("Nothing in the plan yet: {key} adds an item.")
    } else if state.query.is_empty() {
        "Nothing to show.".to_owned()
    } else {
        format!("Nothing matches {}.", text::fit(&state.query, 60))
    }
}
