//! The screen everything else is in front of: the plan's views, on tabs.

use ratatui::layout::Rect;

use super::{
    canvas::{Canvas, Hit},
    dialogs::{Ask, Pick, Search},
    frame::{EDITS, NEXT_LIST, Tell, frame},
    jobs::{Found, Subject, Work},
    keys::Key,
    pages::{PageScreen, Pages},
    state::{State, TeamAsked, Wheel},
    views::{Browse, Decisions, Gantt, Mine, Now, Outline, Told, View},
};
use hark_core::{
    config::{Setting, Tab, Workers},
    format::item::ItemId,
    keys::{Action, Global, Look},
    plan::report::Severity,
    plan::teamwork::Level,
    show::style::{Line, Style},
    teams::{Teams, is_within},
    text,
};

/// Finding things, then order and time, then reference. Problems aren't a view but a status, so they're
/// in a dialog.
///
/// Each tab, the action that shows it, and how its view is made: the one list of them.
const TABS: [(Tab, Look, Made); 7] = [
    (Tab::ForMe, Look::ForMe, new::<Mine>),
    (Tab::Now, Look::Now, new::<Now>),
    (Tab::Outline, Look::Outline, new::<Outline>),
    (Tab::Browse, Look::Browse, new::<Browse>),
    (Tab::Waiting, Look::Waiting, || Box::new(Told::new(Subject::Waiting))),
    (Tab::Gantt, Look::Gantt, new::<Gantt>),
    (Tab::Decisions, Look::Decisions, new::<Decisions>),
];

type Made = fn() -> Box<dyn View>;

fn new<V: View + Default + 'static>() -> Box<dyn View> {
    Box::new(V::default())
}

pub struct MainScreen {
    /// In the order of `TABS`.
    views: Vec<Pane>,
    tab: usize,
}

struct Pane {
    view: Box<dyn View>,
    /// For which state of things it was last made. Most are hidden at any moment, and some are costly in a
    /// large plan: each is made again when it's next shown.
    made: u64,
}

/// What leads here from any other screen.
pub fn leads_here(look: Look) -> bool {
    look == Look::Search || TABS.iter().any(|(_, l, _)| *l == look)
}

impl MainScreen {
    pub fn new(state: &State) -> MainScreen {
        // The tab in your config; or, by default, For me if something open involves you, and else Now.
        let chosen = state
            .plan()
            .config
            .text(Setting::TuiOpeningTab)
            .and_then(Tab::parse)
            .unwrap_or(Tab::Auto);
        let involved = || {
            state
                .me()
                .is_ok_and(|me| state.plan().involving(&me, false).values().any(|i| !i.is_empty()))
        };
        let chosen = match chosen {
            Tab::Auto if involved() => Tab::ForMe,
            Tab::Auto => Tab::Now,
            chosen => chosen,
        };
        // One that's a page is in front of what it would be otherwise.
        let chosen = match chosen {
            Tab::Stack | Tab::Coverage if involved() => Tab::ForMe,
            chosen => chosen,
        };
        let views = TABS.iter().map(|(_, _, new)| Pane { view: new(), made: 0 }).collect();
        MainScreen {
            views,
            tab: TABS.iter().position(|(name, _, _)| *name == chosen).unwrap_or(1),
        }
    }

    fn view(&mut self) -> Option<&mut Box<dyn View>> {
        self.views.get_mut(self.tab).map(|t| &mut t.view)
    }

    /// Make the view on show again, if what it shows may have changed.
    pub fn refresh(&mut self, state: &mut State) {
        let Some(tab) = self.views.get_mut(self.tab) else {
            return;
        };
        if std::mem::replace(&mut tab.made, state.version) != state.version {
            tab.view.refresh(state);
        }
    }

    pub fn current(&self, state: &State) -> Option<ItemId> {
        self.views.get(self.tab)?.view.current(state)
    }

    pub fn arrived(&mut self, state: &mut State, found: &Found) {
        // One that's out of date asks again when it's shown.
        let now = state.version;
        for tab in self.views.iter_mut().filter(|t| t.made == now) {
            tab.view.arrived(state, found);
        }
    }

    fn draw_tabs(&self, state: &State, canvas: &mut Canvas<'_>, area: Rect) {
        let theme = canvas.theme;
        // All of them, with their keys if there's room; else from where the one on show can be seen.
        let names: Vec<(String, &str)> = TABS.iter().map(|(_, a, _)| (state.key_for(*a), a.title())).collect();
        let long: usize = names.iter().map(|(k, n)| text::width(k) + text::width(n) + 4).sum();
        let keyed = long <= usize::from(area.width);
        let wide = |(key, name): &(String, &str)| text::width(name) + 3 + if keyed { text::width(key) + 1 } else { 0 };
        let mut first = 0;
        while names.iter().take(self.tab + 1).skip(first).map(wide).sum::<usize>() > usize::from(area.width)
            && first < self.tab
        {
            first += 1;
        }
        canvas.text(
            area.x,
            area.y + 1,
            area.width,
            &"─".repeat(area.width.into()),
            theme.lined(),
        );
        let mut x = area.x + 1;
        for (n, (key, name)) in names.iter().enumerate().skip(first) {
            let on = n == self.tab;
            let start = x;
            if keyed {
                x += canvas.text(
                    x,
                    area.y,
                    area.right().saturating_sub(x),
                    &format!("{key} "),
                    theme.faint(),
                );
            }
            let style = if on { theme.chosen() } else { theme.text() };
            x += canvas.text(x, area.y, area.right().saturating_sub(x), name, style);
            if on {
                let style = theme.chosen();
                canvas.text(start, area.y + 1, x - start, &"━".repeat(usize::from(x - start)), style);
            }
            canvas.hit(
                Rect {
                    x: start,
                    width: x - start,
                    height: 2,
                    ..area
                },
                Hit::Do(Action::Look(TABS.get(n).map_or(Look::Now, |(_, l, _)| *l))),
            );
            x += 3;
            if x >= area.right() {
                break;
            }
        }
    }

    pub fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>) {
        let lists = self.views.get(self.tab).is_some_and(|t| t.view.has_lists());
        let keys = [
            Action::Look(Look::Pages),
            Action::Look(Look::RootHere),
            Action::Look(Look::HideDone),
            Action::Look(Look::Search),
        ]
        .map(Tell::Do);
        let keys: Vec<Tell> = [Tell::Do(Action::Global(Global::Keys))]
            .into_iter()
            .chain(lists.then_some(NEXT_LIST))
            .chain(keys)
            .chain(EDITS)
            .chain([Tell::Do(Action::Global(Global::Quit))])
            .collect();
        let area = frame(state, canvas, &state.root_label(), "", &keys);
        let under = canvas.band(area, [status(state, Some(Look::Decisions))], 3);
        let tabs = Rect { height: 2, ..under };
        self.draw_tabs(state, canvas, tabs);
        let rest = Rect {
            y: tabs.bottom(),
            height: area.bottom().saturating_sub(tabs.bottom()),
            ..area
        };
        if let Some(view) = self.view() {
            view.draw(state, canvas, rest);
        }
    }

    /// Whether the key meant something here.
    pub fn key(&mut self, state: &mut State, key: Key) -> bool {
        if let Some(Action::Look(look)) = state.keymap.action(key, |a| matches!(a, Action::Look(_))) {
            self.act(state, look);
            return true;
        }
        self.view().is_some_and(|v| v.key(state, key))
    }

    pub fn act(&mut self, state: &mut State, look: Look) {
        match look {
            Look::ForMe | Look::Now | Look::Outline | Look::Browse | Look::Waiting | Look::Gantt | Look::Decisions => {
                if let Some(tab) = TABS.iter().position(|(_, l, _)| *l == look) {
                    self.tab = tab;
                }
            }
            Look::Pages => state.open(Pages::default()),
            Look::CatchUp | Look::Standup | Look::Stack | Look::Coverage => state.open(PageScreen::new(look)),
            Look::RootHere | Look::WholePlan | Look::Team | Look::HideDone | Look::Search => {
                let current = self.current(state);
                filter(state, look, current);
            }
            Look::FoldDone => {
                state.fold_done = !state.fold_done;
                state.reshow();
            }
            Look::Workers => ask_workers(state),
            // Only the chart depends on these, and it looks at them when it's drawn.
            Look::ZoomIn => state.zoom = (state.zoom + 1).min(8),
            Look::ZoomOut => state.zoom = state.zoom.saturating_sub(1).max(1),
        }
    }

    pub fn click(&mut self, state: &mut State, hit: &Hit) {
        self.view().into_iter().for_each(|v| v.click(state, hit));
    }

    pub fn wheel(&mut self, state: &mut State, down: bool, at: Wheel) {
        self.view().into_iter().for_each(|v| v.wheel(state, down, at));
    }
}

/// What's shown, and what's wrong. `tabs_to`: the last tab, where they're told of.
pub fn status(state: &State, tabs_to: Option<Look>) -> Line {
    let mut parts = vec![Line::styled(Style::BOLD, state.root_label())];
    if let Some(turning) = state.spinner(Work::Reading) {
        parts.push(Line::busy(turning, "reloading"));
    }
    if let Some(team) = state.team_label() {
        parts.push(Line::plain("team ").with(Style::CHOSEN, team));
    }
    if !state.query.is_empty() {
        parts.push(Line::plain("search ").with(Style::CHOSEN, &state.query));
    }
    if state.hide_done {
        parts.push(Line::plain("open items only"));
    }
    let (errors, warnings) = (
        state.plan().count(Severity::Error),
        state.plan().count(Severity::Warning) + state.questions.count(Severity::Warning),
    );
    let problems = state.key_for(Global::Problems);
    if errors > 0 {
        parts.push(Line::styled(
            Style::WRONG,
            format!("{}: {problems}", text::count(errors, "error")),
        ));
    } else if warnings > 0 {
        parts.push(Line::styled(
            Style::WARNING,
            format!("{}: {problems}", text::count(warnings, "warning")),
        ));
    }
    if state.messages.unread > 0 {
        let many = text::count(state.messages.unread, "unread message");
        parts.push(Line::styled(
            Style::CHOSEN,
            format!("{many}: {}", state.key_for(Global::Messages)),
        ));
    }
    if let Some(last) = tabs_to {
        let [first, last, pages, search, keys] = [
            Action::Look(Look::ForMe),
            Action::Look(last),
            Action::Look(Look::Pages),
            Action::Look(Look::Search),
            Action::Global(Global::Keys),
        ]
        .map(|a| state.key_for(a));
        parts.push(Line::dim(format!(
            "{first}-{last} views, {pages} pages, {search} search, ctrl+p commands, {keys} keys"
        )));
    }
    parts
        .into_iter()
        .reduce(|one, two| one.and("   ").join(two))
        .unwrap_or_default()
}

/// What narrows what every view shows. `current`: the item that the cursor is on.
pub fn filter(state: &mut State, look: Look, current: Option<ItemId>) {
    match look {
        Look::RootHere => current.into_iter().for_each(|id| state.set_root(Some(id))),
        Look::WholePlan => state.set_root(None),
        Look::Team => ask_team(state),
        Look::HideDone => {
            state.hide_done = !state.hide_done;
            state.reshow();
        }
        Look::Search => {
            let search = Search::new(state);
            state.open(search);
        }
        _ => {}
    }
}

/// Choose a team from the tree of them, each with how much it has.
fn ask_team(state: &mut State) {
    let plan = state.plan().clone();
    if plan.teams.as_ref().is_none_or(Teams::is_empty) {
        return state.warn("No teams are defined yet: ctrl+p has a command to add one.");
    }
    let count = |level: &Level| {
        let untaken = if level.untaken > 0 {
            format!(", {} untaken", level.untaken)
        } else {
            String::new()
        };
        format!("{} open{untaken}", level.open)
    };
    let yours = plan.view_of(plan.me().ok().as_deref()).teams;
    let mut options = vec![(None, "Everyone".to_owned())];
    if !yours.is_empty() {
        let names = text::join(yours.iter().map(|t| &t.name), ", ");
        options.push((Some(TeamAsked::Yours), format!("Your teams: {names}")));
    }
    let levels = plan.levels();
    for (own, below) in &levels {
        let indent = "  ".repeat(own.team.matches('.').count());
        options.push((
            Some(TeamAsked::Own(own.team.clone())),
            format!("{indent}{}  {}", own.team, count(own)),
        ));
        let has_below = levels
            .iter()
            .any(|(l, _)| l.team != own.team && is_within(&l.team, &own.team));
        if has_below {
            options.push((
                Some(TeamAsked::Below(own.team.clone())),
                format!("{indent}  and all below it  {}", count(below)),
            ));
        }
    }
    let current = state.team.clone();
    state.open(
        Pick::new("Whose work?", options, Some(&current), |state, team| {
            state.show_team(team);
        })
        .enter("shows it"),
    );
}

fn ask_workers(state: &mut State) {
    let now = match state.workers() {
        Workers::All => "all".to_owned(),
        Workers::Assigned => "assigned".to_owned(),
        Workers::Limit(n) => n.to_string(),
    };
    let hint = "A whole number, assigned for as many as have open work, or all for as many as the work allows. \
                For now only: gantt.workers in your config is what it starts from.";
    state.open(
        Ask::new("How many people are there?", &now, hint, |state, typed| {
            let typed = typed.trim().to_lowercase();
            state.told_workers = Some(match typed.parse::<usize>() {
                _ if typed == "all" => Workers::All,
                _ if typed == "assigned" => Workers::Assigned,
                Ok(n) if n > 0 && typed.bytes().all(|b| b.is_ascii_digit()) => Workers::Limit(n),
                _ => {
                    state.warn("Give a whole number above 0, assigned, or all.");
                    return false;
                }
            });
            state.reshow();
            true
        })
        .enter("applies"),
    );
}
