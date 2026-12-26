//! What to look at first, and what involves you.

use std::collections::{BTreeSet, HashMap, HashSet};

use ratatui::layout::Rect;

use super::{View, holds_up, inside};
use crate::{
    canvas::{Canvas, Hit},
    item::ItemScreen,
    jobs::{Found, Work},
    keys::Key,
    list::{Section, Sections},
    state::{State, Wheel},
};
use hark_core::{
    config::Workers,
    format::item::{Handle, ItemId, Role},
    history::handoffs,
    history::questions,
    plan::schedule,
    plan::{Begun, Item, Plan},
    show::render::{self, Badge, Beside},
    show::style::{Line, Style},
    text,
};

const HANDED: usize = 0;
const STARTED: usize = 1;
const READY: usize = 2;
const DECISIONS: usize = 3;
const DATES: usize = 4;
/// Rows a section shows before it scrolls by itself.
const MOST: usize = 12;

fn ids<'p>(items: impl IntoIterator<Item = &'p Item>) -> Vec<ItemId> {
    items.into_iter().map(|i| i.id.clone()).collect()
}

/// What any view of sections of items does with a key or a click.
fn moved(sections: &mut Sections<ItemId>, state: &mut State, key: Key) -> bool {
    match key {
        Key::ENTER => {
            if let Some(id) = sections.chosen() {
                state.open(ItemScreen::new(id));
            }
        }
        Key::TAB | Key::BACK_TAB => {
            let forward = key == Key::TAB;
            let _ = sections.next(forward) || sections.first(forward);
        }
        _ => return sections.list().is_some_and(|l| l.moved(key)),
    }
    true
}

fn clicked(sections: &mut Sections<ItemId>, state: &mut State, hit: &Hit) {
    if let Hit::Row { list, row, .. } = hit {
        let already = std::mem::replace(&mut sections.focus, *list) == *list;
        if sections.list().is_some_and(|l| l.clicked(*row)) && already {
            moved(sections, state, Key::ENTER);
        }
    }
}

fn handed_section() -> Section<ItemId> {
    Section::new("Handed to you", true, MOST).rare()
}

fn how_handed(plan: &Plan, items: &[&Item]) -> HashMap<ItemId, Line> {
    let how = |item: &&Item| Some((item.id.clone(), Line::dim(handoffs::said(plan, item)?.words())));
    items.iter().filter_map(how).collect()
}

/// Work in progress, what can start, decisions owed, and dates in trouble.
pub struct Now {
    sections: Sections<ItemId>,
    /// Who had each that was handed to you, since when, and why.
    handed: HashMap<ItemId, Line>,
    /// How much waits for each decision.
    holds: HashMap<ItemId, usize>,
    /// Why each that's ready is where it is, where it doesn't say so itself.
    turns: HashMap<ItemId, Vec<Line>>,
    overdue: Vec<ItemId>,
    stale: BTreeSet<ItemId>,
    /// What's late only for the days that some don't work, and whose.
    days_off: HashMap<ItemId, String>,
    /// As of the last look at git.
    begun: Begun,
    /// How many people what's at risk was worked out for.
    workers: Workers,
}

impl Default for Now {
    fn default() -> Now {
        let titles = [
            "In progress",
            "Ready to start",
            "Waiting on a decision",
            "Overdue or at risk",
        ];
        Now {
            sections: Sections::of(
                std::iter::once(handed_section())
                    .chain(titles.into_iter().map(|t| Section::new(t, true, MOST)))
                    .collect(),
            ),
            handed: HashMap::new(),
            holds: HashMap::new(),
            turns: HashMap::new(),
            overdue: Vec::new(),
            stale: BTreeSet::new(),
            days_off: HashMap::new(),
            begun: Begun::new(),
            workers: Workers::Assigned,
        }
    }
}

impl Now {
    fn fill(&mut self, state: &State) {
        let plan = state.plan().clone();
        let had = self.sections.chosen().cloned();
        let me = state.me().ok();
        let lists = plan.work_lists(me.as_deref(), &self.begun);
        let shown = |items: Vec<&Item>| ids(items.into_iter().filter(|i| state.is_shown(i)));
        self.holds = lists.decisions.iter().map(|(i, n)| (i.id.clone(), *n)).collect();
        self.turns = lists
            .ready
            .iter()
            .map(|r| (r.item.id.clone(), render::turn(r)))
            .filter(|(_, marks)| !marks.is_empty())
            .collect();
        let decisions = lists.decisions.iter().map(|(i, _)| *i).collect();
        self.workers = schedule::workers(&plan);
        self.overdue = shown(lists.overdue);
        self.handed = how_handed(&plan, &lists.handed);
        for (n, rows) in [
            shown(lists.handed),
            shown(lists.started),
            shown(lists.ready.iter().map(|r| r.item).collect()),
            shown(decisions),
            self.overdue.clone(),
        ]
        .into_iter()
        .enumerate()
        {
            self.sections.set(n, rows);
        }
        had.iter().for_each(|had| self.sections.follow(had));
        self.sections.settle();
    }
}

impl View for Now {
    fn refresh(&mut self, state: &mut State) {
        self.fill(state);
        // What needs the schedule and git arrives later, and is added to what's on screen.
        let started = !self.sections.keys_of(STARTED).is_empty();
        state.spawn(Work::Risk, move |plan| {
            let ((at_risk, days_off), (begun, stale)) = rayon::join(
                || {
                    let made = schedule::build(plan, plan.config.workers());
                    let whose = schedule::at_risk_for(plan, &made);
                    let said = whose.into_iter().filter_map(|(row, who)| {
                        let said = match who.as_slice() {
                            [one] => format!("{one}'s days off"),
                            _ => "days off".to_owned(),
                        };
                        Some((plan.at(row)?.id.clone(), said))
                    });
                    (made.at_risk, said.collect())
                },
                || {
                    let begun = plan.begun_on_branches().clone();
                    let stale = if started || !begun.is_empty() {
                        questions::stale(plan)
                    } else {
                        BTreeSet::new()
                    };
                    (begun, stale)
                },
            );
            Found::Risk {
                at_risk,
                days_off,
                stale,
                begun,
            }
        });
    }

    fn arrived(&mut self, state: &mut State, found: &Found) {
        let Found::Risk {
            at_risk,
            days_off,
            stale,
            begun,
        } = found
        else {
            return;
        };
        if self.begun != *begun {
            self.begun.clone_from(begun);
            self.fill(state);
        }
        let overdue: HashSet<&ItemId> = self.overdue.iter().collect();
        let risky = state
            .plan()
            .in_order()
            .filter(|i| at_risk.contains(&i.row) && !overdue.contains(&i.id) && state.is_shown(i));
        let dates = self.overdue.iter().cloned().chain(ids(risky)).collect();
        self.sections.set(DATES, dates);
        self.sections.settle();
        self.stale.clone_from(stale);
        self.days_off.clone_from(days_off);
    }

    fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>, area: Rect) {
        let plan = &state.plan();
        let (turning, workers) = (state.spinner(Work::Risk), self.workers);
        if let Some(dates) = self.sections.parts.get_mut(DATES) {
            dates.note = turning.map_or_else(
                || Line::dim(format!("for {workers}")),
                |s| Line::busy(s, "working out what's at risk"),
            );
        }
        let (stale, holds, begun, days_off) = (&self.stale, &self.holds, &self.begun, &self.days_off);
        self.sections.draw(canvas, area, 0, true, |section, id, width| {
            let Some(item) = plan.get(id) else {
                return Line::default();
            };
            let mut marks = Vec::new();
            if section == STARTED && stale.contains(id) {
                marks.push(Line::styled(Style::WRONG, "stale"));
            }
            let on = begun.get(id).filter(|_| section == STARTED);
            // Its name is on the item's page: there's no room here for that and for who has it.
            marks.extend(on.map(|_| Line::styled(Style::UNDER_WAY, "branch")));
            if section == HANDED {
                marks.extend(self.handed.get(id).cloned());
            }
            if section == READY {
                marks.extend(self.turns.get(id).into_iter().flatten().cloned());
            }
            if section == DATES {
                marks.extend(days_off.get(id).map(|why| Line::styled(Style::WRONG, why)));
            }
            if section == DECISIONS {
                marks.extend(holds.get(id).and_then(|n| holds_up(*n)));
            }
            let mut side = Line::default();
            if let Some(s) = turning.filter(|_| section == STARTED) {
                side = Line::busy(s, "checking  ");
            }
            render::fitted(
                plan,
                item,
                width,
                Beside {
                    marks,
                    side: Some(side.join(inside(plan, item))),
                    plain: true,
                    // The plan here has it as ready.
                    skip: if on.is_some() { &[Badge::State] } else { &[] },
                },
            )
        });
    }

    fn has_lists(&self) -> bool {
        true
    }

    fn key(&mut self, state: &mut State, key: Key) -> bool {
        moved(&mut self.sections, state, key)
    }

    fn click(&mut self, state: &mut State, hit: &Hit) {
        clicked(&mut self.sections, state, hit);
    }

    fn wheel(&mut self, _: &mut State, down: bool, _: Wheel) {
        self.sections.list().into_iter().for_each(|l| l.wheel(down));
    }

    fn current(&self, _: &State) -> Option<ItemId> {
        self.sections.chosen().cloned()
    }
}

/// The open work that involves you: whoever git's user.email belongs to in people.yml.
pub struct Mine {
    /// What was handed to you, then a section for each role.
    sections: Sections<ItemId>,
    handed: HashMap<ItemId, Line>,
    /// You, or why that can't be told.
    me: Result<(Handle, String), String>,
}

const ROLES: [(Role, &str); 4] = [
    (Role::Assignee, "Assigned to you"),
    (Role::Owner, "You own"),
    (Role::Mentioned, "Mentioning you"),
    (Role::Watcher, "You watch"),
];

impl Default for Mine {
    fn default() -> Mine {
        Mine {
            sections: Sections::of(
                std::iter::once(handed_section())
                    .chain(ROLES.iter().map(|(_, t)| Section::new(t, true, MOST)))
                    .collect(),
            ),
            handed: HashMap::new(),
            me: Err(String::new()),
        }
    }
}

impl View for Mine {
    fn refresh(&mut self, state: &mut State) {
        let had = self.sections.chosen().cloned();
        let label = |me: &Handle| {
            state
                .plan()
                .people
                .as_ref()
                .and_then(|p| p.get(me))
                .map_or_else(|| me.to_string(), |p| p.label())
        };
        self.me = state
            .me()
            .map(|me| (me.clone(), label(&me)))
            .map_err(|why| why.to_string());
        let involving = self
            .me
            .as_ref()
            .map(|(me, _)| state.plan().involving(me, false))
            .unwrap_or_default();
        let plan = state.plan();
        let me = self.me.as_ref().ok().map(|(me, _)| me.clone());
        let to_me = |i: &&Item| state.is_shown(i) && me.as_ref().is_some_and(|me| plan.is_handed_to(i, me));
        let handed: Vec<&Item> = involving.values().flatten().copied().filter(to_me).collect();
        self.handed = how_handed(plan, &handed);
        self.sections.set(HANDED, ids(handed));
        for (n, (role, _)) in ROLES.iter().enumerate() {
            let items = involving
                .get(role)
                .into_iter()
                .flatten()
                .copied()
                .filter(|i| state.is_shown(i) && !to_me(i));
            self.sections.set(n + 1, ids(items));
        }
        had.iter().for_each(|had| self.sections.follow(had));
        self.sections.settle();
    }

    fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>, area: Rect) {
        let said = match &self.me {
            Ok((_, label)) => Line::dim("You are ").and(label),
            Err(why) => Line::styled(Style::WARNING, why).with(Style::DIM, "  ctrl+p: Add yourself"),
        };
        let used = canvas.paragraph(
            Rect {
                x: area.x + 1,
                width: area.width.saturating_sub(2),
                ..area
            },
            said,
            canvas.theme.text(),
        );
        let rest = Rect {
            y: area.y + used + 1,
            height: area.height.saturating_sub(used + 1),
            ..area
        };
        let (plan, me) = (&state.plan(), self.me.as_ref().ok().map(|(me, _)| me));
        self.sections.draw(canvas, rest, 0, true, |section, id, width| {
            let Some(item) = plan.get(id) else {
                return Line::default();
            };
            let here = match section.checked_sub(1) {
                None => Some(Role::Assignee),
                Some(n) => ROLES.get(n).map(|(r, _)| *r),
            };
            let also: Vec<_> = me
                .map(|me| item.involves(me))
                .unwrap_or_default()
                .into_iter()
                .filter(|r| Some(*r) != here)
                .collect();
            let side = if also.is_empty() {
                Line::default()
            } else {
                Line::dim(format!("also {}  ", text::join(also, ", ")))
            };
            render::fitted(
                plan,
                item,
                width,
                Beside {
                    marks: self.handed.get(id).cloned().into_iter().collect(),
                    side: Some(side.join(inside(plan, item))),
                    plain: true,
                    ..Beside::default()
                },
            )
        });
    }

    fn has_lists(&self) -> bool {
        true
    }

    fn key(&mut self, state: &mut State, key: Key) -> bool {
        moved(&mut self.sections, state, key)
    }

    fn click(&mut self, state: &mut State, hit: &Hit) {
        clicked(&mut self.sections, state, hit);
    }

    fn wheel(&mut self, _: &mut State, down: bool, _: Wheel) {
        self.sections.list().into_iter().for_each(|l| l.wheel(down));
    }

    fn current(&self, _: &State) -> Option<ItemId> {
        self.sections.chosen().cloned()
    }
}
