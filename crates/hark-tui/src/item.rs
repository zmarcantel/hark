//! One item, whole: what it says, and what's around it. And all it needs, or that waits for it.

use std::{collections::HashMap, path::Path};

use jiff::tz::TimeZone;
use ratatui::layout::Rect;

use super::{
    canvas::{Canvas, Hit},
    commit::{CommitScreen, Row},
    frame::{EDITS, NEXT_LIST, Tell, frame},
    jobs::{Found, Work},
    keys::Key,
    links::{copy, follow},
    list::{List, Section, Sections},
    markdown::Page,
    state::{Layer, Opened, State, Step, Wheel},
    views::text_and_side,
};
use hark_core::{
    format::item::ItemId,
    format::wait::Wait,
    history::handoffs,
    history::{Branch, Mention},
    keys::{Action, Detail, Global, Look},
    plan::{Item, Plan},
    show::render::{self, Badge, Beside},
    show::style::{Line, Style},
};

const REQUIRES: usize = 0;
const UNBLOCKS: usize = 1;
const CHILDREN: usize = 2;
const BRANCHES: usize = 3;
const COMMITS: usize = 4;
const MOST: usize = 14;
/// Commits listed.
const COMMITS_SHOWN: usize = 20;
/// Columns from which a commit's date leaves room for what it says.
const DATED_FROM: usize = 60;

pub struct ItemScreen {
    id: ItemId,
    /// None until it's first shown.
    opened: Option<Opened>,
    just_made: bool,
    page: Page,
    side: Sections<Row>,
    /// Its commits, as they're listed.
    commits: Vec<Mention>,
    /// Whether the keyboard is in the lists at the side, and not the text.
    on_side: bool,
    /// Whether git has answered. What it said stays up while it's asked again.
    told: bool,
    /// Where every branch was when what's shown was asked for.
    refs: Option<String>,
}

impl ItemScreen {
    /// The page of one just made.
    pub fn just_made(id: &ItemId) -> ItemScreen {
        ItemScreen {
            just_made: true,
            ..ItemScreen::new(id)
        }
    }

    pub fn new(id: &ItemId) -> ItemScreen {
        let lists = ["Requires", "Unblocks", "Children"].map(|t| Section::new(t, false, MOST));
        let branches = Section::text("Branches");
        let commits = Section {
            text: branches.text.clone(),
            ..Section::new("Commits", false, COMMITS_SHOWN)
        };
        ItemScreen {
            id: id.clone(),
            just_made: false,
            opened: None,
            page: Page::default(),
            side: Sections::of(lists.into_iter().chain([branches, commits]).collect()),
            commits: Vec::new(),
            on_side: false,
            told: false,
            refs: None,
        }
    }

    /// The branches and commits, off the screen's thread since a long history takes a while; and only if a
    /// commit, a switch or a fetch moved something since they were last asked for, none of which need
    /// change the plan.
    fn look_at_git(&self, state: &mut State) {
        if state.jobs.busy(Work::Git) && self.refs.is_some() {
            return;
        }
        let (item, had) = (self.id.clone(), self.refs.clone());
        state.spawn(Work::Git, move |plan| {
            let refs = plan.history.state();
            if Some(&refs) == had.as_ref() {
                return Found::Same;
            }
            let branches = plan
                .history
                .branches(plan.known())
                .ok()
                .flatten()
                .map(|b| b.for_item(&item).cloned().collect())
                .unwrap_or_default();
            let commits = plan.history.mentions(plan.known(), &item, COMMITS_SHOWN);
            Found::Git {
                item,
                refs,
                branches,
                commits,
            }
        });
    }

    fn show_git(&mut self, zone: &TimeZone, item: &Item, branches: &[Branch], commits: &[Mention]) {
        let none = || vec![Line::dim("none")];
        let branch = |b: &Branch| {
            let mut line = Line::default();
            if b.current {
                line = line.with(Style::GOOD, "* ");
            }
            line = line.and(&b.name).with(Style::DIM, format!("  {}", b.state(zone)));
            if let Some(doubt) = b.doubt(&item.id) {
                line = line.with(Style::DIM, format!(", {doubt}"));
            }
            if b.merged && item.is_open() {
                line.with(Style::WARNING, "  done?")
            } else {
                line
            }
        };
        let lines: Vec<Line> = branches.iter().map(branch).collect();
        if let Some(part) = self.side.parts.get_mut(BRANCHES) {
            part.text = Some(if lines.is_empty() { none() } else { lines });
        }
        if let Some(part) = self.side.parts.get_mut(COMMITS) {
            part.text = None;
            part.list
                .set(commits.iter().map(|c| Row::Commit(c.sha.clone())).collect());
        }
        self.commits = commits.to_vec();
    }
}

fn link(id: &ItemId) -> Line {
    Line::styled(Style::PLAIN.linked(), id.to_string())
}

/// The lines above an item's text: itself, where it is, who's on it, and how it's going.
fn about(plan: &Plan, item: &Item) -> Vec<Line> {
    let mut out = vec![render::heading(plan, item, &[Badge::People, Badge::Due])]; // said in full further down
    let mut trail = plan.ancestors(item);
    trail.reverse();
    if !trail.is_empty() {
        let named = trail.iter().map(|a| link(&a.id).and(format!(" {}", a.shown())));
        let all = named.reduce(|one, two| one.and(" › ").join(two)).unwrap_or_default();
        out.push(Line::plain("in: ").join(all));
    }
    if let Some(of) = &item.duplicate {
        out.push(Line::plain("duplicate of: ").join(match plan.get(of) {
            Some(other) => link(of).and(format!(" {}", other.shown())),
            None => Line::plain(of.to_string()),
        }));
    }
    let who = render::people_line(item);
    if !who.is_empty() {
        out.push(Line::styled(Style::PERSON, who));
    }
    let teams = render::teams_line(plan, item);
    if !teams.is_empty() {
        out.push(Line::plain("teams: ").with(Style::PERSON, teams));
    }
    let mut details: Vec<Line> = Vec::new();
    if let Some(said) = plan.rollup(item).and_then(|r| r.describe(&plan.week)) {
        details.push(Line::plain(format!("children: {said}")));
    }
    if let Some(elsewhere) = plan.elsewhere(item) {
        details.push(Line::plain(format!("elsewhere: {}", elsewhere.describe(plan))));
    }
    if let Some((due, of)) = plan.effective_due(item) {
        let style = if plan.is_overdue(item) {
            Style::WRONG
        } else {
            Style::DIM
        };
        let mut said = Line::styled(style, format!("due {due}"));
        if of.id != item.id {
            said = said.with(style, " (from ").join(link(&of.id)).with(style, ")");
        }
        details.push(said);
    }
    if item.started.is_some() || item.finished.is_some() {
        details.push(Line::dim(render::dates(&plan.week, item)));
    }
    if let Some(how) = handoffs::said(plan, item) {
        details.push(Line::dim(format!("handed off {}", how.words())));
    }
    if let Some(line) = details.into_iter().reduce(|one, two| one.and("  ").join(two)) {
        out.push(line);
    }
    out
}

impl ItemScreen {
    /// Where the link leads that's chosen at the side, if one is.
    fn address(&self, state: &State) -> Option<String> {
        let Some(Row::Wait(n)) = self.side.chosen().filter(|_| self.on_side) else {
            return None;
        };
        let plan = state.plan();
        let waiting = plan.waiting(plan.get(&self.id)?);
        match waiting.get(*n)?.wait {
            Wait::Link { url, .. } => Some(url.clone()),
            _ => None,
        }
    }
}

impl Layer for ItemScreen {
    fn fills(&self) -> bool {
        true
    }

    fn edits(&self) -> bool {
        true
    }

    fn current(&self, _: &State) -> Option<ItemId> {
        Some(self.id.clone())
    }

    fn just_made(&self) -> bool {
        self.just_made
    }

    fn page(&self) -> Option<ItemId> {
        Some(self.id.clone())
    }

    fn refresh(&mut self, state: &mut State, top: bool) -> Step {
        let plan = state.plan().clone();
        let there = plan.get(&self.id);
        let Some(item) = self.opened.as_ref().map_or(there, |o| o.now(&plan, &self.id)) else {
            // Only what's in front can be closed: this closes when nothing is in front of it.
            if top {
                let other = there
                    .map(|i| format!(" {} is another item now: {}.", i.id, i.shown()))
                    .unwrap_or_default();
                state.warn(format!("What was {} is no longer in the plan.{other}", self.id));
                return Step::Close;
            }
            return Step::Stay;
        };
        if item.id != self.id {
            state.warn(format!("{} is {} now.", self.id, item.id));
            self.id = item.id.clone();
        }
        self.opened = Some(Opened::new(item));
        let body = plan.body(item);
        let heading = format!("# {}: {}\n", item.id, item.title);
        let body = body.trim_start_matches('\n');
        self.page.set(body.strip_prefix(&heading).unwrap_or(body));
        self.side.set(
            REQUIRES,
            plan.requires(item)
                .iter()
                .map(|r| Row::Item(r.id.clone()))
                .chain((0..plan.waiting(item).len()).map(Row::Wait))
                .collect(),
        );
        self.side.set(
            UNBLOCKS,
            plan.blocks(item).iter().map(|i| Row::Item(i.id.clone())).collect(),
        );
        self.side.set(
            CHILDREN,
            plan.children_in_order(item).map(|i| Row::Item(i.id.clone())).collect(),
        );
        self.refs = None; // asked again, in case the settings that say what counts have changed
        self.look_at_git(state);
        state.look_up(self.page.hashes());
        Step::Stay
    }

    fn tick(&mut self, state: &mut State) {
        self.look_at_git(state);
        state.look_up(self.page.hashes());
    }

    fn arrived(&mut self, state: &mut State, found: &Found) {
        if let (
            Found::Git {
                item,
                refs,
                branches,
                commits,
            },
            Some(shown),
        ) = (found, state.plan().get(&self.id))
            && *item == self.id
        {
            self.refs = Some(refs.clone());
            self.told = true;
            self.show_git(&state.plan().zone, shown, branches, commits);
            state.commits.ask_again();
            state.look_up(self.page.hashes());
        }
    }

    fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>) {
        let keys = [
            Tell::Do(Action::Global(Global::Keys)),
            Tell::Key(Key::ESCAPE, "Back"),
            NEXT_LIST,
            Tell::Do(Action::Detail(Detail::Needs)),
            Tell::Do(Action::Detail(Detail::Unblocks)),
        ];
        let keys: Vec<Tell> = keys.into_iter().chain(EDITS).collect();
        let plan = &state.plan();
        let Some(item) = plan.get(&self.id) else {
            frame(state, canvas, &self.id, "", &keys);
            return;
        };
        let area = frame(state, canvas, &item.id, item.kind.word(), &keys);
        let body = canvas.band(area, about(plan, item), area.height / 2);
        let (words, side) = text_and_side(canvas, body);
        self.page.draw(canvas, words, &state.commits);
        if let Some(turning) = state.spinner(Work::Git).filter(|_| !self.told) {
            for part in [BRANCHES, COMMITS] {
                let part = self.side.parts.get_mut(part);
                part.into_iter()
                    .for_each(|p| p.text = Some(vec![Line::busy(turning, "asking git")]));
            }
        }
        let commits = &self.commits;
        self.side
            .draw(canvas, side, 0, self.on_side, |_, row, width| match row {
                Row::Item(id) => plan
                    .get(id)
                    .map(|item| render::fitted(plan, item, width, Beside::default()))
                    .unwrap_or_default(),
                Row::Commit(sha) => commits
                    .iter()
                    .find(|c| c.sha == *sha)
                    .map(|c| Line::plain(render::mention_line(c, width >= DATED_FROM)).linked(&c.short))
                    .unwrap_or_default(),
                Row::Wait(n) => plan
                    .waiting(item)
                    .get(*n)
                    .map(|w| {
                        let line = render::waiting(plan, w, item);
                        match w.wait {
                            Wait::Link { url, .. } => {
                                line.linked(plan.config.sites.short(url).unwrap_or_else(|| url.clone()))
                            }
                            _ => line,
                        }
                    })
                    .unwrap_or_default(),
                Row::File(_) => Line::default(),
            });
    }

    fn key(&mut self, state: &mut State, key: Key) -> Step {
        let mine = |a: Action| {
            matches!(
                a,
                Action::Detail(Detail::Needs | Detail::Unblocks | Detail::CopyLink) | Action::Look(Look::RootHere)
            )
        };
        match state.keymap.action(key, mine) {
            Some(Action::Look(Look::RootHere)) => state.set_root(Some(self.id.clone())),
            Some(Action::Detail(Detail::CopyLink)) => match self.address(state) {
                Some(address) => copy(state, &address),
                None => state.warn("Choose a link under Requires to copy its address."),
            },
            Some(action) => state.open(Closure::new(&self.id, action == Action::Detail(Detail::Needs))),
            None => match key {
                Key::ESCAPE | Key::BACKSPACE => return Step::Close,
                Key::TAB | Key::BACK_TAB => {
                    let forward = key == Key::TAB;
                    self.on_side = if self.on_side {
                        self.side.next(forward)
                    } else {
                        self.side.first(forward)
                    };
                }
                Key::ENTER if self.on_side => match self.side.chosen() {
                    Some(Row::Item(id)) => state.open(ItemScreen::new(id)),
                    Some(Row::Commit(sha)) => state.open(CommitScreen::new(sha)),
                    _ => {
                        if let Some(address) = self.address(state) {
                            follow(state, Path::new(""), &address, |_| false);
                        }
                    }
                },
                _ if self.on_side && self.side.list().is_some_and(|l| l.moved(key)) => {}
                _ if !self.on_side && self.page.moved(key) => {}
                _ => return Step::Pass,
            },
        }
        Step::Stay
    }

    fn click(&mut self, state: &mut State, hit: &Hit) -> Step {
        match hit {
            Hit::Link(href) => {
                let from = state
                    .plan()
                    .get(&self.id)
                    .and_then(|i| state.plan().path(i).parent().map(std::path::Path::to_owned));
                follow(state, &from.unwrap_or_default(), href, |anchor| self.page.go_to(anchor));
            }
            Hit::Row { list, row, .. } => {
                let already = self.on_side && self.side.focus == *list;
                (self.on_side, self.side.focus) = (true, *list);
                if self.side.list().is_some_and(|l| l.clicked(*row)) && already {
                    self.key(state, Key::ENTER);
                } else if let Some(address) = self.address(state) {
                    copy(state, &address);
                }
            }
            _ => {}
        }
        Step::Stay
    }

    fn wheel(&mut self, _: &mut State, down: bool, at: Wheel) {
        if at.right {
            self.side.scroll(down)
        } else {
            self.page.wheel(down)
        }
    }
}

// -- what an item needs, or unblocks --------------------------------------------------------------

/// Everything an item needs before it can start, or everything waiting on it, at any distance.
pub struct Closure {
    id: ItemId,
    needs: bool,
    list: List<ItemId>,
    distance: HashMap<ItemId, usize>,
}

/// Items reached through requirements, and how far each is. Upwards, needing a parent means needing all
/// that's under it, so a parent brings its descendants along.
fn reached<'p>(plan: &'p Plan, from: &'p Item, needs: bool) -> HashMap<ItemId, usize> {
    let mut out: HashMap<ItemId, usize> = HashMap::new();
    let mut edge = vec![from];
    for step in 1.. {
        let mut next = Vec::new();
        for item in edge {
            let reached: Vec<&Item> = if needs { plan.requires(item) } else { plan.blocks(item) };
            for found in reached {
                if found.id != from.id && found.is_live() && !out.contains_key(&found.id) {
                    out.insert(found.id.clone(), step);
                    next.push(found);
                }
            }
        }
        if next.is_empty() {
            break;
        }
        edge = next;
    }
    out
}

impl Closure {
    pub fn new(id: &ItemId, needs: bool) -> Closure {
        Closure {
            id: id.clone(),
            needs,
            list: List::default(),
            distance: HashMap::new(),
        }
    }
}

impl Layer for Closure {
    fn fills(&self) -> bool {
        true
    }

    fn edits(&self) -> bool {
        true
    }

    fn current(&self, _: &State) -> Option<ItemId> {
        self.list.chosen().cloned()
    }

    fn refresh(&mut self, state: &mut State, top: bool) -> Step {
        let plan = state.plan().clone();
        let Some(item) = plan.get(&self.id) else {
            return if top { Step::Close } else { Step::Stay };
        };
        self.distance = reached(&plan, item, self.needs);
        let mut ids: Vec<ItemId> = plan
            .in_order()
            .filter(|i| self.distance.contains_key(&i.id))
            .map(|i| i.id.clone())
            .collect();
        if !self.needs {
            ids.reverse();
        }
        self.list.set(ids);
        Step::Stay
    }

    fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>) {
        let title = state
            .plan()
            .get(&self.id)
            .map(|i| format!("{}: {}", i.id, i.shown()))
            .unwrap_or_default();
        let title = format!("{}{title}", if self.needs { "Needed before " } else { "Waiting on " });
        let keys: Vec<Tell> = [Tell::Key(Key::ESCAPE, "Back"), Tell::Key(Key::ENTER, "Open")]
            .into_iter()
            .chain(EDITS)
            .collect();
        let area = frame(state, canvas, &title, "", &keys);
        let wide = area.width.saturating_sub(2);
        if self.list.is_empty() {
            let none = if self.needs {
                "Nothing: it can start."
            } else {
                "Nothing waits on it."
            };
            let rows = Rect {
                x: area.x + 1,
                y: area.y + 1,
                width: wide,
                height: area.height.saturating_sub(1),
            };
            canvas.nothing(rows, none);
            return;
        }
        canvas.line(area.x + 1, area.y, wide, Line::styled(Style::COLUMN, "distance  item"));
        let rows = Rect {
            y: area.y + 1,
            height: area.height.saturating_sub(1),
            ..area
        };
        let (plan, distance) = (&state.plan(), &self.distance);
        self.list.draw(canvas, rows, 0, true, |_, id, width| {
            let far = distance.get(id).copied().unwrap_or(0);
            let lead = Line::dim(format!("{far:>9}  "));
            plan.get(id)
                .map(|i| {
                    lead.join(render::fitted(
                        plan,
                        i,
                        width.saturating_sub(11),
                        Beside {
                            plain: true,
                            ..Beside::default()
                        },
                    ))
                })
                .unwrap_or_default()
        });
    }

    fn key(&mut self, state: &mut State, key: Key) -> Step {
        match key {
            Key::ESCAPE | Key::BACKSPACE => return Step::Close,
            Key::ENTER => self
                .list
                .chosen()
                .into_iter()
                .for_each(|id| state.open(ItemScreen::new(id))),
            _ if self.list.moved(key) => {}
            _ => return Step::Pass,
        }
        Step::Stay
    }

    fn click(&mut self, state: &mut State, hit: &Hit) -> Step {
        match hit {
            Hit::Row { row, .. } if self.list.clicked(*row) => self.key(state, Key::ENTER),
            _ => Step::Stay,
        }
    }

    fn wheel(&mut self, _: &mut State, down: bool, _: Wheel) {
        self.list.wheel(down);
    }
}
