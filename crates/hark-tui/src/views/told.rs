//! What a command prints, as a page: waiting, catch-up, and the standup. An item in it can be chosen and opened.

use std::collections::HashSet;

use ratatui::layout::Rect;

use super::View;
use crate::{
    canvas::{Canvas, Hit, cells, scrolled},
    item::ItemScreen,
    jobs::{Found, Subject, Work},
    keys::Key,
    state::{State, TeamsShown, Wheel},
    theme::Behind,
};
use hark_core::{
    format::item::ItemId,
    history::catchup::{self, Asked},
    history::resume,
    history::standup::Standup,
    history::waits,
    plan::between::between,
    plan::{Item, Plan, Row as Place},
    show,
    show::page::Page,
    show::standup::Shown,
    show::style::Line,
};

/// How many items a catch-up tells of in full, by where you were with them.
const MINE: usize = 3;
/// How many dates that moved it says why of: each is worked out by itself.
const EXPLAINED: usize = 10;

pub struct Told {
    subject: Subject,
    page: Page,
    /// Whether it has been worked out at all.
    is_there: bool,
    /// The row with the cursor, which is about an item.
    chosen: Option<usize>,
    /// The rows as they were broken to fit so many columns, each with which one it's of.
    laid: Vec<(usize, Line)>,
    wide: usize,
    offset: usize,
    height: usize,
    /// Whether to go where the cursor is.
    follows: bool,
}

impl Told {
    pub fn new(subject: Subject) -> Told {
        Told {
            subject,
            page: Page::default(),
            is_there: false,
            chosen: None,
            laid: Vec::new(),
            wide: 0,
            offset: 0,
            height: 1,
            follows: false,
        }
    }

    fn about(&self, row: usize) -> Option<&ItemId> {
        self.page.rows.get(row)?.about.as_ref()
    }

    /// The rows with items, in order.
    fn items(&self) -> impl DoubleEndedIterator<Item = usize> {
        let rows = self.page.rows.iter().enumerate();
        rows.filter(|(_, row)| row.about.is_some()).map(|(n, _)| n)
    }

    fn most(&self) -> usize {
        self.laid.len().saturating_sub(self.height)
    }

    fn choose(&mut self, row: Option<usize>) {
        self.follows = row.is_some();
        self.chosen = row.or(self.chosen);
    }

    fn show(&mut self, page: Page) {
        let had = self.chosen.and_then(|row| Some((row, self.about(row)?.clone())));
        self.page = page;
        (self.is_there, self.wide) = (true, 0);
        // An item can be in several places: the nearest to where it was.
        let place = had.and_then(|(row, id)| {
            let same = self.items().filter(|n| self.about(*n) == Some(&id));
            same.min_by_key(|n| n.abs_diff(row))
        });
        self.follows = place.is_some() && self.offset > 0;
        self.chosen = place.or_else(|| self.items().next());
    }

    fn lay_out(&mut self, wide: usize) {
        if self.wide == wide {
            return;
        }
        self.wide = wide;
        let rows = self.page.rows.iter().enumerate();
        let rows = rows.flat_map(|(n, row)| row.line.clone().hung(wide).into_iter().map(move |line| (n, line)));
        self.laid = rows.collect();
    }

    /// Up or down a page, with the cursor on the first item there.
    fn turn(&mut self, down: bool) {
        let page = self.height.saturating_sub(1).max(1);
        self.scroll(down, page);
        let there: HashSet<usize> = self
            .laid
            .iter()
            .skip(self.offset)
            .take(self.height)
            .map(|(n, _)| *n)
            .collect();
        let first = self.items().find(|n| there.contains(n));
        self.chosen = first.or(self.chosen);
    }

    fn scroll(&mut self, down: bool, by: usize) {
        self.follows = false;
        self.offset = if down {
            (self.offset + by).min(self.most())
        } else {
            self.offset.saturating_sub(by)
        };
    }

    /// The first item of the next part, or of the one before, going round.
    fn next_part(&mut self, forward: bool) {
        let mut firsts: Vec<usize> = Vec::new();
        let mut is_first = false;
        for (n, row) in self.page.rows.iter().enumerate() {
            is_first |= row.is_heading;
            if is_first && row.about.is_some() {
                firsts.push(n);
                is_first = false;
            }
        }
        let here = self.chosen.unwrap_or(0);
        let next = if forward {
            firsts.iter().find(|n| **n > here).or(firsts.first())
        } else {
            // Of the part before this one, not of this.
            let own = firsts.iter().rposition(|n| *n <= here);
            let before = own.and_then(|n| n.checked_sub(1)).and_then(|n| firsts.get(n));
            before.or(firsts.last())
        };
        self.choose(next.copied());
    }
}

impl View for Told {
    fn refresh(&mut self, state: &mut State) {
        let (subject, teams) = (self.subject, state.teams_shown().cloned());
        let (plan, root) = (state.plan(), state.root.clone());
        let wanted: HashSet<Place> = match subject {
            // What other teams have counts too, where some are shown: they may wait for these.
            Subject::Waiting => state.found_in_any_team(),
            _ => plan.items().filter(|i| state.is_found(i)).map(|i| i.row).collect(),
        };
        let is_all = state.query.is_empty() && root.is_none();
        state.spawn(Work::Page(subject), move |plan| {
            let wanted = |i: &Item| wanted.contains(&i.row);
            let page = match subject {
                Subject::Waiting => waiting(plan, teams.as_ref(), &wanted),
                Subject::CatchUp => catch_up(plan, teams.as_ref(), root.as_ref()),
                Subject::Standup => standup(plan, teams.as_ref(), &wanted, is_all),
            };
            Found::Page(subject, page)
        });
    }

    fn arrived(&mut self, _: &mut State, found: &Found) {
        if let Found::Page(subject, page) = found
            && *subject == self.subject
        {
            self.show(page.clone());
        }
    }

    fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>, area: Rect) {
        let area = Rect {
            x: area.x + 1,
            width: area.width.saturating_sub(1),
            ..area
        };
        let busy = state
            .spinner(Work::Page(self.subject))
            .map(|turning| Line::busy(turning, "working it out"));
        if !self.is_there {
            busy.into_iter().for_each(|said| {
                canvas.line(area.x, area.y, area.width, said);
            });
            return;
        }
        self.height = usize::from(area.height).max(1);
        self.lay_out(usize::from(area.width.saturating_sub(3)).max(1));
        if let Some(chosen) = self.chosen.filter(|_| self.follows) {
            let at = self.laid.iter().position(|(n, _)| *n == chosen).unwrap_or(0);
            // With what's above the first of them, its heading at least.
            let is_first = self.items().next() == Some(chosen) && at < self.height;
            let to = scrolled(self.offset, at, self.height, self.laid.len());
            self.offset = if is_first { 0 } else { to };
        }
        self.offset = self.offset.min(self.most());
        for ((n, line), y) in self.laid.iter().skip(self.offset).zip(area.y..area.bottom()) {
            let row = Rect {
                y,
                width: area.width.saturating_sub(2),
                height: 1,
                ..area
            };
            if self.chosen == Some(*n) {
                canvas.fill(row, Behind::Cursor);
            }
            canvas.line(row.x, y, row.width, line.clone());
            if self.about(*n).is_some() {
                canvas.hit(
                    row,
                    Hit::Row {
                        list: 0,
                        row: *n,
                        column: 0,
                    },
                );
            }
        }
        canvas.scroll_bar(area, self.offset, self.laid.len());
        if let Some(said) = busy {
            let wide = cells(said.width()).min(area.width);
            canvas.line(area.right().saturating_sub(wide + 2), area.y, wide, said);
        }
    }

    fn key(&mut self, state: &mut State, key: Key) -> bool {
        let here = self.chosen.unwrap_or(0);
        match key {
            Key::UP | Key::DOWN => {
                let down = key == Key::DOWN;
                let next = if down {
                    self.items().find(|n| *n > here)
                } else {
                    self.items().rev().find(|n| *n < here)
                };
                match next {
                    None => self.scroll(down, 1),
                    next => self.choose(next),
                }
            }
            Key::PAGE_UP => self.turn(false),
            Key::PAGE_DOWN => self.turn(true),
            Key::HOME => {
                let first = self.items().next();
                self.choose(first);
                self.scroll(false, usize::MAX);
            }
            Key::END => {
                let last = self.items().next_back();
                self.choose(last);
                self.scroll(true, self.laid.len());
            }
            Key::TAB | Key::BACK_TAB => self.next_part(key == Key::TAB),
            Key::ENTER => {
                let id = self.current(state);
                id.iter().for_each(|id| state.open(ItemScreen::new(id)));
            }
            _ => return false,
        }
        true
    }

    fn click(&mut self, state: &mut State, hit: &Hit) {
        let Hit::Row { row, .. } = hit else {
            return;
        };
        if self.chosen.replace(*row) == Some(*row) {
            self.key(state, Key::ENTER);
        }
    }

    fn wheel(&mut self, _: &mut State, down: bool, _: Wheel) {
        self.scroll(down, 3);
    }

    /// One that's gone, as in what was dropped or archived, can't be changed.
    fn current(&self, state: &State) -> Option<ItemId> {
        let id = self.about(self.chosen?)?;
        state.plan().get(id).map(|i| i.id.clone())
    }

    fn has_lists(&self) -> bool {
        true
    }
}

fn waiting(plan: &Plan, teams: Option<&TeamsShown>, wanted: &dyn Fn(&Item) -> bool) -> Page {
    let view = teams.and_then(|t| t.view(plan));
    let between = view.as_ref().map(|view| (view, between(plan, view, wanted)));
    let mut all = waits::waited(plan, wanted);
    all.retain(|w| view.as_ref().is_none_or(|v| plan.is_of(w.on, &v.teams)));
    show::waiting::page(plan, between.as_ref().map(|(v, b)| (*v, b)), &all, usize::MAX)
}

/// Yours; or what the teams that are shown have, or everyone's where hark can't tell who you are.
/// `is_all`: that nothing is left out of what's `wanted`.
fn standup(plan: &Plan, teams: Option<&TeamsShown>, wanted: &dyn Fn(&Item) -> bool, is_all: bool) -> Page {
    let view = teams.and_then(|t| t.view(plan));
    let (who, unknown) = match plan.me() {
        _ if view.is_some() => (None, None),
        Ok(me) => (Some(me), None),
        Err(why) => (None, Some(format!("Everyone's, because {why}."))),
    };
    let mut all = Standup::new(plan, None, who.as_deref(), wanted);
    if !is_all {
        all.asked = None; // what isn't here can't be matched
    }
    if let Some(view) = view {
        all = all.of(view, wanted);
    }
    show::standup::page(plan, &all, Shown::ALL, unknown.as_deref())
}

/// Where you were, and what happened since. `root`: about that and what it needs, instead of what's yours.
fn catch_up(plan: &Plan, teams: Option<&TeamsShown>, root: Option<&ItemId>) -> Page {
    let (who, unknown) = match plan.me() {
        Ok(me) => (Some(me), None),
        Err(why) => (None, Some(why.to_string())),
    };
    let has_teams = plan.teams.as_ref().is_some_and(|t| !t.is_empty());
    let shown = teams.and_then(|t| t.view(plan));
    let shown = shown.map(|view| view.teams);
    let yours = || who.as_ref().filter(|_| has_teams).map(|who| plan.teams_with(who));
    let teams = shown.or_else(yours);
    let alone = resume::is_alone(plan);
    let mine = resume::resume(plan, who.as_deref(), MINE);
    let asked = Asked {
        since: None,
        or_last: Some(plan.config.catchup_goes_back()),
        who: who.as_deref(),
        unknown,
        alone,
        teams: teams.map(|all| all.iter().map(|t| t.name.clone()).collect()),
        milestone: root,
        explain: EXPLAINED,
    };
    let told = catchup::catchup(plan, &asked);
    let why_not = told.as_ref().err().map(ToString::to_string);
    let told = show::catchup::Told {
        mine: Some(&mine),
        rest: told.as_ref().ok(),
        why_not,
        who: None,
        alone,
    };
    show::catchup::page(plan, &told, usize::MAX, MINE)
}
