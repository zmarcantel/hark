//! Dialogs with more than one thing to fill in: an item to choose, a new item, a person, a team.

use std::collections::BTreeSet;

use ratatui::layout::Rect;
use strum::VariantArray;

use super::{
    canvas::{Canvas, Hit, cells},
    dialogs::{Leaving, people_like},
    edit_text::Typed,
    keys::{Code, Key, Modifiers},
    list::List,
    parts::Choice,
    state::{Layer, State, Step},
};
use hark_core::{
    change::ops::{NewItem, words},
    change::request::Assign,
    config::LabelGroup,
    format::item::{ItemId, Kind, Status},
    people::{self, ME, Person, PersonError, Username, Work},
    plan::search::{In, Words},
    plan::{Item, Plan},
    show::style::{Line, Style},
    teams::Team,
    text,
};

/// Uses what a form holds. Whether it was taken; if not, the form stays.
type Taken<T> = Box<dyn FnMut(&mut State, T) -> bool>;

fn closes(yes: bool) -> Step {
    if yes { Step::Close } else { Step::Stay }
}

// -- choosing an item ------------------------------------------------------------------------------

/// Matches listed: past these, another word finds it sooner than the arrows.
const SHOWN: usize = 30;
const ROWS: usize = 8;

/// A box that holds an item, with what it could be under it: what's suggested until you type, then what
/// matches. Empty means none.
pub struct ItemBox {
    typed: Typed,
    suggested: Vec<ItemId>,
    found: List<ItemId>,
    /// Whether one is highlighted, which a suggestion isn't until you go to it.
    picked: bool,
    open: bool,
    of: Of,
    /// The item it was last given, and what it shows for that.
    held: Option<(ItemId, String)>,
}

/// Which items a box finds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Of {
    /// Those that others can go under, by their titles.
    Holders,
    /// Any, by all that's in them.
    All,
}

fn can_hold(kind: Kind) -> bool {
    matches!(kind, Kind::Milestone | Kind::Task)
}

/// Items for what's typed: the one with that id, then those with the words, the likeliest first. What looks
/// like an id may be a word too, such as "add". To go to an item is mostly to type its id, so it's first there; of
/// those that others go under, one with no digit in it comes last.
fn matching(plan: &Plan, typed: &str, of: Of) -> Vec<ItemId> {
    // A whole id is that item or none: another with digits like it would be taken for it.
    if plan
        .ids
        .parse(typed.trim_start_matches(':'))
        .is_some_and(|id| plan.get(&id).is_none())
    {
        return Vec::new();
    }
    let (within, fits) = match of {
        Of::Holders => (In::Titles, (|i: &Item| can_hold(i.kind)) as fn(&Item) -> bool),
        Of::All => (In::Everything, (|_| true) as fn(&Item) -> bool),
    };
    let hits = Words::new(typed).search(plan, within, fits);
    let mut found: Vec<ItemId> = hits
        .iter()
        .take(SHOWN)
        .filter_map(|h| Some(plan.at(h.row)?.id.clone()))
        .collect();
    if let Some(item) = plan.canonical(typed).and_then(|i| plan.get(&i)).filter(|i| fits(i)) {
        found.retain(|i| *i != item.id);
        let at = if of == Of::All || typed.contains(|c: char| c.is_ascii_digit()) {
            0
        } else {
            found.len()
        };
        found.insert(at, item.id.clone());
    }
    found
}

/// Choices begin a column in, under what's typed in the fields around them.
fn after_one(place: Rect) -> Rect {
    Rect {
        x: place.x + 1,
        width: place.width.saturating_sub(1),
        ..place
    }
}

impl ItemBox {
    pub fn new(plan: &Plan, suggested: Vec<ItemId>, value: Option<&ItemId>) -> ItemBox {
        let mut seen = BTreeSet::new();
        let fit = |i: &ItemId| plan.get(i).is_some_and(|i| can_hold(i.kind));
        let suggested = suggested
            .into_iter()
            .filter(|i| fit(i) && seen.insert(i.clone()))
            .take(SHOWN)
            .collect();
        let mut out = ItemBox {
            typed: Typed::line(""),
            suggested,
            found: List::default(),
            picked: false,
            open: false,
            of: Of::Holders,
            held: None,
        };
        value.into_iter().for_each(|v| out.hold(plan, v));
        out
    }

    /// For any item, to go to.
    pub fn of_all() -> ItemBox {
        ItemBox {
            typed: Typed::line(""),
            suggested: Vec::new(),
            found: List::default(),
            picked: false,
            open: false,
            of: Of::All,
            held: None,
        }
    }

    fn hold(&mut self, plan: &Plan, id: &ItemId) {
        let shown = plan
            .get(id)
            .map_or_else(|| id.to_string(), |i| format!("{id}  {}", i.title));
        self.typed = Typed::line(&shown);
        self.typed.select_all(); // it can be replaced by typing, with nothing to rub out first
        self.held = Some((id.clone(), shown));
        self.open = false;
    }

    /// Whether what it was given has been changed since.
    fn changed(&self) -> bool {
        self.held.as_ref().map_or("", |(_, shown)| shown.as_str()) != self.typed.text()
    }

    /// The keyboard has come to it, or what's typed is different.
    pub fn list(&mut self, plan: &Plan) {
        let text = self.typed.text();
        let typed = self.changed() && !text.trim().is_empty();
        self.found = List::of(if typed {
            matching(plan, text.trim(), self.of)
        } else {
            self.suggested.clone()
        });
        (self.open, self.picked) = (!self.found.is_empty(), typed);
    }

    /// Take the highlighted item. Whether there was one to take.
    pub fn settle(&mut self, plan: &Plan) -> bool {
        let chosen = self.found.chosen().filter(|_| self.open && self.picked).cloned();
        chosen.iter().for_each(|id| self.hold(plan, id));
        self.open = false;
        chosen.is_some()
    }

    /// The id it holds; or what's typed, if that finds no item, so that using it says why; or None.
    pub fn value(&self, plan: &Plan) -> Option<String> {
        if let Some(id) = self.found.chosen().filter(|_| self.open && self.picked) {
            return Some(id.to_string());
        }
        let text = self.typed.text();
        let text = text.trim();
        match &self.held {
            _ if text.is_empty() => None,
            Some((id, _)) if !self.changed() => Some(id.to_string()),
            _ => Some(
                matching(plan, text, self.of)
                    .first()
                    .map_or_else(|| text.to_owned(), ToString::to_string),
            ),
        }
    }

    pub fn key(&mut self, plan: &Plan, key: Key) -> bool {
        if self.open && matches!(key, Key::PAGE_UP | Key::PAGE_DOWN) {
            self.picked = true;
            return self.found.moved(key);
        }
        if matches!(key, Key::UP | Key::DOWN) {
            if !self.open {
                self.list(plan);
            } else if self.picked {
                self.found.round(key == Key::DOWN);
            } else {
                self.picked = true;
                self.found.go_to(if key == Key::DOWN { 0 } else { usize::MAX });
            }
            return true;
        }
        let before = self.typed.text();
        let meant = self.typed.key(key);
        if self.typed.text() != before {
            self.list(plan);
        }
        meant
    }

    pub fn paste(&mut self, plan: &Plan, text: &str) {
        self.typed.insert(text);
        self.list(plan);
    }

    pub fn clicked(&mut self, plan: &Plan, row: usize) {
        self.picked = true;
        self.found.go_to(row);
        self.settle(plan);
    }

    pub fn height(&self) -> u16 {
        1 + if self.open {
            cells(self.found.len().min(ROWS))
        } else {
            0
        }
    }

    pub fn draw(&mut self, plan: &Plan, canvas: &mut Canvas<'_>, area: Rect, field: usize, focused: bool, hint: &str) {
        self.typed
            .draw_line(canvas, Rect { height: 1, ..area }, field, focused, hint);
        let sought = self.changed() && !self.typed.text().trim().is_empty();
        if focused && sought && self.found.is_empty() && area.height > 1 {
            let rows = Rect {
                x: area.x + 1,
                y: area.y + 1,
                width: area.width.saturating_sub(1),
                height: area.height - 1,
            };
            canvas.nothing(rows, "No item matches.");
        }
        if self.open {
            let rows = Rect {
                y: area.y + 1,
                height: self.height().saturating_sub(1).min(area.height.saturating_sub(1)),
                ..area
            };
            self.found.draw(canvas, rows, LISTED, self.picked, |_, id, _| {
                plan.get(id)
                    .map(|i| {
                        Line::plain(" ")
                            .with(Style::DIM, id.as_str())
                            .and(format!("  {}", i.title))
                    })
                    .unwrap_or_default()
            });
        }
    }
}

/// What the rows of an item box's list are called.
const LISTED: usize = 99;

/// Choose an item, or none, and act on it.
pub struct PickItem {
    prompt: String,
    hint: &'static str,
    found: ItemBox,
    accept: Taken<Option<String>>,
}

impl PickItem {
    pub fn new(
        state: &State,
        prompt: String,
        hint: &'static str,
        mut found: ItemBox,
        accept: impl FnMut(&mut State, Option<String>) -> bool + 'static,
    ) -> PickItem {
        found.list(state.plan());
        PickItem {
            prompt,
            hint,
            found,
            accept: Box::new(accept),
        }
    }
}

impl Layer for PickItem {
    fn typing(&self) -> bool {
        true
    }

    fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>) {
        let area = canvas.dialog(80, cells(ROWS) + 5, "");
        let used = canvas.question(area, &self.prompt);
        let room = Rect {
            y: area.y + used,
            height: area.height.saturating_sub(used + 2),
            ..area
        };
        self.found.draw(
            state.plan(),
            canvas,
            room,
            0,
            true,
            "an id, or words from the title, labels, or text",
        );
        canvas.keys(area, self.hint);
    }

    fn key(&mut self, state: &mut State, key: Key) -> Step {
        let plan = state.plan().clone();
        match key {
            Key::ESCAPE => return Step::Close,
            Key::ENTER if (self.accept)(state, self.found.value(&plan)) => return Step::Close,
            Key::ENTER => {}
            _ => {
                self.found.key(&plan, key);
            }
        }
        Step::Stay
    }

    fn click(&mut self, state: &mut State, hit: &Hit) -> Step {
        if let Hit::Row { row, .. } = hit {
            self.found.clicked(state.plan(), *row);
        }
        Step::Stay
    }

    fn paste(&mut self, state: &mut State, text: &str) {
        self.found.paste(state.plan(), text);
    }
}

// -- a new item ------------------------------------------------------------------------------------

/// The new item form's fields, in the order they're shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, VariantArray)]
enum Field {
    Title,
    Kind,
    Under,
    Impact,
    Estimate,
    Due,
    Labels,
    Requires,
    Assignees,
    Owner,
}

impl Field {
    fn label(self) -> &'static str {
        match self {
            Field::Title => "Title",
            Field::Kind => "Kind",
            Field::Under => "Under",
            Field::Impact => "Impact",
            Field::Estimate => "Estimate",
            Field::Due => "Due",
            Field::Labels => "Labels",
            Field::Requires => "Requires",
            Field::Assignees => "Assignees",
            Field::Owner => "Owner",
        }
    }

    /// What's shown in it while it's empty.
    fn hint(self) -> &'static str {
        match self {
            Field::Title => "Title",
            Field::Kind => "",
            Field::Under => "words from its title, or an id; empty for the top",
            Field::Impact => "XS, S, M, L, or XL",
            Field::Estimate => "like 3d or 1d4h",
            Field::Due => "like 2027-02-26",
            Field::Labels => "separated by spaces",
            Field::Requires => "ids, like T00003 T00005",
            Field::Assignees => "handles, or me",
            Field::Owner => "a handle, or me",
        }
    }

    /// Its row: what a click on it says.
    fn row(self) -> usize {
        self as usize
    }
}

/// What's shown in the labels in no group while there are none.
const OTHERS: &str = "labels in no group, separated by spaces";

// -- groups of labels -----------------------------------------------------------------------------

/// One choice for each group of labels the config names: one of its labels, or none.
struct Picks {
    groups: Vec<LabelGroup>,
    /// What the item is, which says whether it needs one of a group.
    kind: Kind,
    chosen: Vec<Option<usize>>,
}

impl Picks {
    /// What these labels have chosen of each group.
    fn new(plan: &Plan, kind: Kind, labels: &[String]) -> Picks {
        let groups = plan.config.label_groups();
        let chosen = groups
            .iter()
            .map(|g| g.chosen(labels).and_then(|l| g.labels.iter().position(|o| o == l)))
            .collect();
        Picks { groups, kind, chosen }
    }

    fn len(&self) -> usize {
        self.groups.len()
    }

    /// The choices a group's row shows: none first, unless one is required.
    fn choices(&self, group: usize) -> Vec<Option<usize>> {
        let Some(g) = self.groups.get(group) else {
            return Vec::new();
        };
        let none = (!g.is_required_of(self.kind)).then_some(None);
        none.into_iter().chain((0..g.labels.len()).map(Some)).collect()
    }

    /// The choice so many along, round from the last to the first.
    fn step(&mut self, group: usize, by: isize) {
        let choices = self.choices(group);
        let Some(chosen) = self.chosen.get_mut(group) else {
            return;
        };
        let many = choices.len().cast_signed();
        let here = choices.iter().position(|c| c == chosen);
        let next = match here {
            Some(at) => (at.cast_signed() + by).rem_euclid(many),
            // Nothing chosen of a required group yet: right takes the first, left the last.
            None if by > 0 => 0,
            None => many - 1,
        };
        *chosen = choices.get(next.cast_unsigned()).copied().flatten();
    }

    /// The next label, after the chosen one, that starts with this letter.
    fn letter(&mut self, group: usize, first: char) {
        let Some(g) = self.groups.get(group) else {
            return;
        };
        let after = self.chosen.get(group).copied().flatten().map_or(0, |c| c + 1);
        let many = g.labels.len();
        let found = (0..many)
            .map(|n| (after + n) % many)
            .find(|n| g.labels.get(*n).is_some_and(|l| l.starts_with(first)));
        if let (Some(found), Some(chosen)) = (found, self.chosen.get_mut(group)) {
            *chosen = Some(found);
        }
    }

    fn set(&mut self, group: usize, choice: Option<usize>) {
        if let Some(chosen) = self.chosen.get_mut(group) {
            *chosen = choice;
        }
    }

    /// The labels chosen, in the groups' order.
    fn labels(&self) -> Vec<String> {
        self.groups
            .iter()
            .zip(&self.chosen)
            .filter_map(|(g, c)| g.labels.get((*c)?).cloned())
            .collect()
    }

    /// Whether a label is in any group: what's typed beside the groups is the rest.
    fn grouped(&self, label: &str) -> bool {
        self.groups.iter().any(|g| g.labels.iter().any(|l| l == label))
    }

    /// The first required group that nothing is chosen from.
    fn missing(&self) -> Option<usize> {
        self.groups
            .iter()
            .zip(&self.chosen)
            .position(|(g, c)| g.is_required_of(self.kind) && c.is_none())
    }

    /// What a group's row is called: its name, with a capital.
    fn name(&self, group: usize) -> String {
        let name = self.groups.get(group).map_or("", |g| g.name.as_str());
        let mut letters = name.chars();
        letters
            .next()
            .map(|f| f.to_uppercase().chain(letters).collect())
            .unwrap_or_default()
    }

    /// A group's choices, the chosen one marked, on one line.
    fn draw(&self, canvas: &mut Canvas<'_>, place: Rect, group: usize, focused: bool) {
        let theme = canvas.theme;
        let Some(g) = self.groups.get(group) else {
            return;
        };
        let chosen = self.chosen.get(group).copied().flatten();
        let choices = self.choices(group).into_iter().map(|choice| {
            let word = choice.and_then(|c| g.labels.get(c)).map_or("none", String::as_str);
            Choice {
                word: word.to_owned(),
                chosen: choice == chosen,
                danger: false,
                hit: Hit::Pick { group, choice },
            }
        });
        let x = canvas.choices(after_one(place), focused, choices);
        if g.is_required_of(self.kind) && chosen.is_none() {
            canvas.text(x, place.y, place.right().saturating_sub(x), "pick one", theme.faint());
        }
    }

    /// What a key does to a group's row, if anything.
    fn key(&mut self, group: usize, key: Key) -> bool {
        match key {
            Key::LEFT => self.step(group, -1),
            Key::RIGHT | Key::SPACE => self.step(group, 1),
            Key(Modifiers::NONE, Code::Char(c)) if c.is_alphanumeric() => self.letter(group, c),
            _ => return false,
        }
        true
    }
}

// -- a new item ------------------------------------------------------------------------------------

/// Where the new item form's cursor is: on a field, or on a group of labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum At {
    Field(Field),
    Group(usize),
}

/// A new item: its title, kind and parent, and whatever else is known already.
pub struct NewForm {
    fields: Vec<Typed>,
    under: ItemBox,
    picks: Picks,
    at: At,
    /// All of it, as it was when it opened.
    was: String,
    leaving: Leaving,
    accept: Taken<NewItem>,
}

impl NewForm {
    pub fn new(plan: &Plan, under: ItemBox, accept: impl FnMut(&mut State, NewItem) -> bool + 'static) -> NewForm {
        let mut form = NewForm {
            fields: vec![Typed::line(""); Field::VARIANTS.len()],
            under,
            picks: Picks::new(plan, Kind::Task, &[]),
            at: At::Field(Field::Title),
            was: String::new(),
            leaving: Leaving::default(),
            accept: Box::new(accept),
        };
        form.was = form.all();
        form
    }

    /// Everything that's been filled in or chosen.
    fn all(&self) -> String {
        let typed: Vec<String> = self.fields.iter().map(|f| f.text().trim().to_owned()).collect();
        let under = self.under.typed.text();
        format!("{typed:?} {:?} {under:?} {:?}", self.picks.kind, self.picks.chosen)
    }

    /// Its rows, in order: the groups come before the labels that are in none.
    fn order(&self) -> Vec<At> {
        let mut out = Vec::new();
        for &field in Field::VARIANTS {
            if field == Field::Labels {
                out.extend((0..self.picks.len()).map(At::Group));
            }
            out.push(At::Field(field));
        }
        out
    }

    /// The row so many after the cursor's, round from the last to the first.
    fn after(&self, by: isize) -> At {
        let order = self.order();
        let here = order.iter().position(|a| *a == self.at).unwrap_or(0).cast_signed();
        let at = (here + by).rem_euclid(order.len().cast_signed()).cast_unsigned();
        order.get(at).copied().unwrap_or(self.at)
    }

    fn given(&self, field: Field) -> String {
        self.fields
            .get(field.row())
            .map(Typed::text)
            .unwrap_or_default()
            .trim()
            .to_owned()
    }

    fn make(&mut self, state: &mut State) -> Step {
        let title = self.given(Field::Title);
        if title.is_empty() {
            state.warn("Give the item a title.");
            return Step::Stay;
        }
        if let Some(group) = self.picks.missing() {
            state.warn(format!(
                "Pick its {}: every task has one.",
                self.picks.name(group).to_lowercase()
            ));
            self.go(state, At::Group(group));
            return Step::Stay;
        }
        let one = |n| Some(self.given(n)).filter(|t| !t.is_empty());
        let mut labels = self.picks.labels();
        labels.extend(words(&self.given(Field::Labels)));
        let item = NewItem {
            kind: self.picks.kind,
            parent: self.under.value(state.plan()),
            impact: one(Field::Impact),
            estimate: one(Field::Estimate),
            due: one(Field::Due),
            labels: labels.join(" "),
            requires: self.given(Field::Requires),
            assignees: self.given(Field::Assignees),
            owner: one(Field::Owner),
            ..NewItem::task(title)
        };
        if (self.accept)(state, item) {
            Step::Close
        } else {
            Step::Stay
        }
    }

    fn go(&mut self, state: &State, to: At) {
        let under = At::Field(Field::Under);
        if self.at == under && to != under {
            self.under.settle(state.plan());
        }
        self.at = to;
        if to == under {
            self.under.list(state.plan());
        }
    }

    fn suggestion(&self, state: &State) -> Option<(usize, String, String)> {
        let At::Field(at @ (Field::Assignees | Field::Owner)) = self.at else {
            return None;
        };
        suggested(state, &self.fields.get(at.row())?.text())
    }
}

/// Who's being typed, shown faintly after it: right takes it. How much of what's typed it replaces, the
/// handle, and what's shown: the rest of the handle, or, found some other way, who and why.
fn suggested(state: &State, text: &str) -> Option<(usize, String, String)> {
    let word = text
        .rsplit(|c: char| c.is_whitespace() || c == ',')
        .next()
        .filter(|w| !w.is_empty())?;
    let start = word.to_lowercase();
    let whole = |h: &str| h == start;
    let people = people_like(state, &start);
    let is_someone = whole(ME) || people.iter().any(|(h, _)| whole(h));
    let mut found = std::iter::once((ME.to_owned(), String::new())).chain(people);
    found.find_map(|(handle, hint)| {
        let shown = match handle.strip_prefix(&start) {
            Some("") => return None,
            Some(rest) => rest.to_owned(),
            None if is_someone || handle == ME => return None,
            None => format!(" → {handle} ({hint})"),
        };
        Some((word.len(), handle, shown))
    })
}

impl Layer for NewForm {
    fn typing(&self) -> bool {
        true
    }

    fn unsaved(&self) -> bool {
        self.all() != self.was
    }

    fn refresh(&mut self, _: &mut State, top: bool) -> Step {
        closes(top && self.leaving.agreed())
    }

    fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>) {
        // With groups, the labels are a section of their own, under a heading.
        let grouped = self.picks.len() > 0;
        let heading = usize::from(grouped);
        let rows = cells(Field::VARIANTS.len() + self.picks.len() + heading) + self.under.height() - 1;
        let area = canvas.dialog(80, rows + 4, "New item");
        let theme = canvas.theme;
        let suggestion = self.suggestion(state);
        let in_labels = |at: At| matches!(at, At::Group(_) | At::Field(Field::Labels));
        let mut y = area.y;
        for at in self.order() {
            if y >= area.bottom() {
                break;
            }
            if grouped && at == self.order().into_iter().find(|a| in_labels(*a)).unwrap_or(at) {
                let style = if in_labels(self.at) {
                    theme.chosen()
                } else {
                    theme.heading(false)
                };
                canvas.text(area.x, y, 11, "Labels", style);
                y += 1;
            }
            let place = Rect {
                x: area.x + 11,
                y,
                width: area.width.saturating_sub(11),
                height: 1,
            };
            let field = match at {
                At::Field(field) => field,
                At::Group(group) => {
                    let focused = self.at == at;
                    canvas.label(area.x + 2, y, 9, &self.picks.name(group), focused);
                    self.picks.draw(canvas, place, group, focused);
                    y += 1;
                    continue;
                }
            };
            let (focused, mut hint) = (at == self.at, field.hint());
            // Beside the groups, what's typed is the labels in none.
            let others = field == Field::Labels && self.picks.len() > 0;
            if others {
                hint = OTHERS;
            }
            let (label, x) = match field {
                Field::Title => ("", area.x),
                Field::Labels if others => ("  Others", area.x + 11),
                _ => (field.label(), area.x + 11),
            };
            canvas.label(area.x, y, 11, label, focused);
            let place = Rect {
                x,
                y,
                width: area.right().saturating_sub(x),
                height: 1,
            };
            match field {
                Field::Kind => {
                    let kinds = [Kind::Task, Kind::Milestone, Kind::Decision];
                    let kinds = kinds.map(|k| Choice {
                        word: k.word().to_owned(),
                        chosen: k == self.picks.kind,
                        danger: false,
                        hit: Hit::Kind(k),
                    });
                    canvas.choices(after_one(place), focused, kinds);
                }
                Field::Under => {
                    let room = Rect {
                        height: self.under.height().min(area.bottom() - y),
                        ..place
                    };
                    self.under.draw(state.plan(), canvas, room, field.row(), focused, hint);
                    y += room.height - 1;
                }
                _ => {
                    if let Some(typed) = self.fields.get_mut(field.row()) {
                        typed.draw_line(canvas, place, field.row(), focused, hint);
                        if let (true, Some((_, _, rest))) = (focused, &suggestion) {
                            let at = place.x + 1 + cells(text::width(&typed.text()));
                            canvas.text(at, y, place.right().saturating_sub(at), rest, theme.faint());
                        }
                    }
                }
            }
            y += if field == Field::Title { 2 } else { 1 };
        }
        let hint = "tab moves on · enter or ctrl+s creates · escape cancels";
        if y + 1 < area.bottom() {
            canvas.keys(area, hint);
        }
    }

    fn key(&mut self, state: &mut State, key: Key) -> Step {
        let plan = state.plan().clone();
        let under = At::Field(Field::Under);
        match (key, self.at) {
            (Key::ESCAPE, _) if self.unsaved() => {
                self.leaving
                    .ask(state, "Close without creating it?", "What you've typed will be lost.");
            }
            (Key::ESCAPE, _) => return Step::Close,
            (Key(Modifiers::CTRL, Code::Char('s')), _) => return self.make(state),
            (Key::TAB, _) => self.go(state, self.after(1)),
            (Key::BACK_TAB, _) => self.go(state, self.after(-1)),
            // The first enter there picks from its list: creating at once would hide what it picked.
            (Key::ENTER, at) if at == under && self.under.settle(&plan) => {}
            (Key::ENTER, _) => return self.make(state),
            (Key::DOWN, at) if at != under => self.go(state, self.after(1)),
            (Key::UP, at) if at != under => self.go(state, self.after(-1)),
            (key, At::Group(group)) => {
                self.picks.key(group, key);
            }
            (_, At::Field(Field::Under)) => {
                self.under.key(&plan, key);
            }
            (Key::LEFT | Key::RIGHT | Key::SPACE, At::Field(Field::Kind)) => {
                let kinds = [Kind::Task, Kind::Milestone, Kind::Decision];
                let here = kinds.iter().position(|k| *k == self.picks.kind).unwrap_or(0);
                let by = if key == Key::LEFT { 2 } else { 1 };
                self.picks.kind = kinds.get((here + by) % 3).copied().unwrap_or(Kind::Task);
            }
            (Key(Modifiers::NONE, Code::Char(first @ ('t' | 'm' | 'd'))), At::Field(Field::Kind)) => {
                self.picks.kind = [Kind::Task, Kind::Milestone, Kind::Decision]
                    .into_iter()
                    .find(|k| k.word().starts_with(first))
                    .unwrap_or(self.picks.kind);
            }
            (key, At::Field(at)) => {
                let rest = if key == Key::RIGHT {
                    self.suggestion(state)
                } else {
                    None
                };
                if let Some(field) = self.fields.get_mut(at.row()).filter(|_| at != Field::Kind) {
                    match rest.filter(|_| field.before_cursor().len() == field.text().len()) {
                        Some((typed, handle, _)) => field.complete(typed, &handle),
                        None => {
                            field.key(key);
                        }
                    }
                }
            }
        }
        Step::Stay
    }

    fn click(&mut self, state: &mut State, hit: &Hit) -> Step {
        match hit {
            Hit::Text { field, column, .. } => {
                if let Some(&to) = Field::VARIANTS.get(*field) {
                    self.go(state, At::Field(to));
                }
                self.fields
                    .get_mut(*field)
                    .into_iter()
                    .for_each(|f| f.pointed_at(0, *column));
            }
            Hit::Row { row, .. } => self.under.clicked(state.plan(), *row),
            Hit::Kind(kind) => {
                self.go(state, At::Field(Field::Kind));
                self.picks.kind = *kind;
            }
            Hit::Pick { group, choice } => {
                self.go(state, At::Group(*group));
                self.picks.set(*group, *choice);
            }
            _ => {}
        }
        Step::Stay
    }

    fn paste(&mut self, state: &mut State, text: &str) {
        match self.at {
            At::Field(Field::Under) => self.under.paste(state.plan(), text),
            At::Field(at) => {
                if let Some(field) = self.fields.get_mut(at.row()) {
                    field.insert(text);
                }
            }
            At::Group(_) => {}
        }
    }
}

// -- an item's labels ------------------------------------------------------------------------------

/// An item's labels, where the config groups some: a choice for each group, and the rest typed.
pub struct LabelsForm {
    id: ItemId,
    picks: Picks,
    other: Typed,
    /// A group's row, or None for the rest.
    at: Option<usize>,
    /// What was chosen and typed when it opened.
    was: (Vec<Option<usize>>, String),
    leaving: Leaving,
    accept: Taken<Vec<String>>,
}

impl LabelsForm {
    pub fn new(plan: &Plan, item: &Item, accept: impl FnMut(&mut State, Vec<String>) -> bool + 'static) -> LabelsForm {
        let picks = Picks::new(plan, item.kind, &item.labels);
        let rest: Vec<&str> = item
            .labels
            .iter()
            .filter(|l| !picks.grouped(l))
            .map(String::as_str)
            .collect();
        LabelsForm {
            id: item.id.clone(),
            at: (picks.len() > 0).then_some(0),
            was: (picks.chosen.clone(), rest.join(" ")),
            leaving: Leaving::default(),
            picks,
            other: Typed::line(&rest.join(" ")),
            accept: Box::new(accept),
        }
    }

    fn go(&mut self, by: isize) {
        let many = (self.picks.len() + 1).cast_signed();
        let here = self.at.unwrap_or(self.picks.len()).cast_signed();
        let next = (here + by).rem_euclid(many).cast_unsigned();
        self.at = (next < self.picks.len()).then_some(next);
    }

    fn done(&mut self, state: &mut State) -> Step {
        let mut labels = self.picks.labels();
        labels.extend(words(&self.other.text()));
        if (self.accept)(state, labels) {
            Step::Close
        } else {
            Step::Stay
        }
    }
}

impl Layer for LabelsForm {
    fn typing(&self) -> bool {
        self.at.is_none()
    }

    fn unsaved(&self) -> bool {
        self.picks.chosen != self.was.0 || self.other.text().trim() != self.was.1
    }

    fn refresh(&mut self, _: &mut State, top: bool) -> Step {
        closes(top && self.leaving.agreed())
    }

    fn draw(&mut self, _: &State, canvas: &mut Canvas<'_>) {
        let rows = cells(self.picks.len()) + 1;
        let area = canvas.dialog(80, rows + 3, &format!("Labels for {}", self.id));
        let mut y = area.y;
        for group in 0..self.picks.len() {
            let place = Rect {
                x: area.x + 11,
                y,
                width: area.width.saturating_sub(11),
                height: 1,
            };
            let focused = self.at == Some(group);
            canvas.label(area.x, y, 11, &self.picks.name(group), focused);
            self.picks.draw(canvas, place, group, focused);
            y += 1;
        }
        let place = Rect {
            x: area.x + 11,
            y,
            width: area.width.saturating_sub(11),
            height: 1,
        };
        canvas.label(area.x, y, 11, "Others", self.at.is_none());
        self.other.draw_line(canvas, place, 0, self.at.is_none(), OTHERS);
        let hint = "tab moves on · ←→ choose · enter saves · escape cancels";
        canvas.keys(area, hint);
    }

    fn key(&mut self, state: &mut State, key: Key) -> Step {
        match (key, self.at) {
            (Key::ESCAPE, _) if self.unsaved() => {
                self.leaving.ask(
                    state,
                    "Close without saving?",
                    "Your changes to its labels will be lost.",
                );
            }
            (Key::ESCAPE, _) => return Step::Close,
            (Key::ENTER | Key(Modifiers::CTRL, Code::Char('s')), _) => return self.done(state),
            (Key::TAB | Key::DOWN, _) => self.go(1),
            (Key::BACK_TAB | Key::UP, _) => self.go(-1),
            (key, Some(group)) => {
                self.picks.key(group, key);
            }
            (key, None) => {
                self.other.key(key);
            }
        }
        Step::Stay
    }

    fn click(&mut self, _: &mut State, hit: &Hit) -> Step {
        match hit {
            Hit::Pick { group, choice } => {
                self.at = Some(*group);
                self.picks.set(*group, *choice);
            }
            Hit::Text { column, .. } => {
                self.at = None;
                self.other.pointed_at(0, *column);
            }
            _ => {}
        }
        Step::Stay
    }

    fn paste(&mut self, _: &mut State, text: &str) {
        if self.at.is_none() {
            self.other.insert(text);
        }
    }
}

// -- where an item stands --------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum To {
    Status(Status),
    /// Done, with everything under it.
    All,
}

/// An item's status and, for one that's put in progress, who has it. Left alone, that's you, or whoever has it
/// already, so enter is all it takes.
pub struct StatusForm {
    id: ItemId,
    list: List<To>,
    words: Vec<&'static str>,
    /// Who has it; None where that's not to be asked.
    who: Option<Typed>,
    /// Who had it when it opened.
    had: String,
    /// Whether that's someone who's at it: they're shown, so starting it for them is meant.
    is_someones: bool,
    /// Said where nobody is typed: who it goes to.
    otherwise: &'static str,
    in_who: bool,
    leaving: Leaving,
    accept: Taken<(To, Assign<'static>)>,
}

impl StatusForm {
    pub fn new(
        state: &State,
        item: &Item,
        accept: impl FnMut(&mut State, (To, Assign<'static>)) -> bool + 'static,
    ) -> StatusForm {
        let plan = state.plan();
        let mut options = vec![
            (To::Status(Status::Todo), "todo"),
            (To::Status(Status::InProgress), "in-progress"),
        ];
        // It needs someone to have it.
        let has_people = plan.people.as_ref().is_some_and(|p| !p.is_empty());
        if item.kind == Kind::Task && has_people && plan.open_children(item).is_empty() {
            options.push((To::Status(Status::HandedOff), "handed-off, to whoever has it next"));
        }
        options.push((To::Status(Status::Done), "done"));
        if !plan.open_children(item).is_empty() {
            options.push((To::All, "done, with everything under it"));
        }
        let (keys, words) = options.into_iter().unzip();
        let mut list = List::of(keys);
        list.choose(&To::Status(item.status));
        let had = text::join(&item.assignees, " ");
        // Nobody can have it where nobody is known of, and a milestone isn't worked on itself.
        let asks = !item.is_milestone() && has_people;
        StatusForm {
            id: item.id.clone(),
            list,
            words,
            who: asks.then(|| Typed::line(&had)),
            otherwise: match state.me() {
                _ if !had.is_empty() || item.status.is_under_way() => "nobody",
                Ok(_) => "you",
                Err(_) => "nobody: hark can't tell who you are",
            },
            had,
            is_someones: !plan.doing(item).is_empty(),
            in_who: false,
            leaving: Leaving::default(),
            accept: Box::new(accept),
        }
    }

    fn done(&mut self, state: &mut State) -> Step {
        let Some(to) = self.list.chosen().copied() else {
            return Step::Stay;
        };
        let assign = match self.who.as_ref().map(Typed::text) {
            Some(typed) if typed.trim() != self.had => Assign::Only(typed.into()),
            _ if self.is_someones => Assign::AsItIs,
            _ => Assign::Starter,
        };
        closes((self.accept)(state, (to, assign)))
    }

    /// Who has it is asked only of what's put in progress or handed off, so giving it to someone chooses the first.
    fn typed(&mut self) {
        if self.unsaved() && self.list.chosen() != Some(&To::Status(Status::HandedOff)) {
            self.list.choose(&To::Status(Status::InProgress));
        }
    }
}

impl Layer for StatusForm {
    fn typing(&self) -> bool {
        self.in_who
    }

    fn unsaved(&self) -> bool {
        self.who.as_ref().is_some_and(|w| w.text().trim() != self.had)
    }

    fn refresh(&mut self, _: &mut State, top: bool) -> Step {
        closes(top && self.leaving.agreed())
    }

    fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>) {
        let many = cells(self.words.len());
        let below = if self.who.is_some() { 2 } else { 0 };
        let area = canvas.dialog(64, many + below + 3, &format!("Status of {}", self.id));
        let rows = Rect {
            height: many.min(area.height),
            ..area
        };
        let words = &self.words;
        self.list.draw(canvas, rows, 0, !self.in_who, |n, _, _| {
            Line::plain(format!(" {}", words.get(n).copied().unwrap_or_default()))
        });
        // While who has it is typed, the list has no cursor, and what's chosen is still to be seen.
        let n = self.list.cursor();
        if let Some(word) = words.get(n).filter(|_| self.in_who) {
            let style = canvas.theme.chosen();
            canvas.text(area.x + 1, area.y + cells(n), area.width, word, style);
        }
        let y = area.y + many + 1;
        if let Some(who) = self.who.as_mut().filter(|_| y + 1 < area.bottom()) {
            canvas.label(area.x, y, 13, "Assigned to", self.in_who);
            let place = Rect {
                x: area.x + 13,
                y,
                width: area.width.saturating_sub(13),
                height: 1,
            };
            who.draw_line(canvas, place, 0, self.in_who, self.otherwise);
            if let Some((_, _, rest)) = suggested(state, &who.text()).filter(|_| self.in_who) {
                let at = place.x + 1 + cells(text::width(&who.text()));
                let style = canvas.theme.faint();
                canvas.text(at, y, place.right().saturating_sub(at), &rest, style);
            }
        }
        canvas.keys(
            area,
            match (self.who.is_some(), self.in_who) {
                (false, _) => "↑↓ choose · enter saves · escape cancels",
                (_, false) => "↑↓ choose · tab who has it · enter saves · escape cancels",
                (_, true) => "→ completes · tab goes back · enter saves · escape cancels",
            },
        );
    }

    fn key(&mut self, state: &mut State, key: Key) -> Step {
        match key {
            Key::ESCAPE if self.unsaved() => {
                self.leaving
                    .ask(state, "Close without saving?", "What you've typed will be lost.");
            }
            Key::ESCAPE => return Step::Close,
            Key::ENTER | Key(Modifiers::CTRL, Code::Char('s')) => return self.done(state),
            Key::TAB | Key::BACK_TAB => self.in_who = !self.in_who && self.who.is_some(),
            Key::UP | Key::DOWN => {
                self.in_who = false;
                self.list.round(key == Key::DOWN);
            }
            Key::SPACE if !self.in_who => return self.done(state),
            _ if !self.in_who => {
                self.list.moved(key);
            }
            _ => {
                if let Some(who) = &mut self.who {
                    let all = who.text();
                    let rest =
                        suggested(state, &all).filter(|_| key == Key::RIGHT && who.before_cursor().len() == all.len());
                    match rest {
                        Some((typed, handle, _)) => who.complete(typed, &handle),
                        None => {
                            who.key(key);
                        }
                    }
                }
                self.typed();
            }
        }
        Step::Stay
    }

    fn click(&mut self, state: &mut State, hit: &Hit) -> Step {
        match hit {
            Hit::Row { row, .. } => {
                self.list.clicked(*row);
                return self.done(state);
            }
            Hit::Text { column, .. } => {
                self.in_who = true;
                self.who.iter_mut().for_each(|w| w.pointed_at(0, *column));
            }
            _ => {}
        }
        Step::Stay
    }

    fn paste(&mut self, _: &mut State, text: &str) {
        if self.in_who {
            self.who.iter_mut().for_each(|w| w.insert(text));
            self.typed();
        }
    }
}

// -- a person --------------------------------------------------------------------------------------

const PERSON: [(&str, &str); 8] = [
    ("Handle", "what items call them: ana, j-smith"),
    ("Name", "Ana Silva"),
    ("Emails", "the addresses they commit with, separated by spaces"),
    ("Username", "elsewhere: ana, or github=ana, slack=ana.r"),
    ("Days", "that they work, if not the project's: mon, tue"),
    ("Hours", "in a day of theirs, if not the project's: 6"),
    ("Away", "2027-05-14, or 2027-03-01..2027-03-12"),
    ("Left", "their last day, like 2027-02-26; empty if they're here"),
];

const TEAM: [(&str, &str); 3] = [
    ("Name", "all of it, after the team it's in: ux, ux.mobile"),
    ("Members", "who do its work: handles, like ana ben"),
    ("Leads", "who answer for its work"),
];

/// What some lines mean, or what's wrong with them. Nothing if there's nothing in them.
type Reads<T> = Box<dyn Fn(&[String]) -> Result<Option<T>, String>>;

/// A form of lines, each with its name.
pub struct LinesForm<T> {
    title: String,
    /// Each line's name, and what goes in it.
    names: &'static [(&'static str, &'static str)],
    fields: Vec<Typed>,
    at: usize,
    feedback: String,
    /// Every field, as it was when it opened.
    was: Vec<String>,
    leaving: Leaving,
    read: Reads<T>,
    accept: Taken<T>,
}

/// Someone's handle, name, emails, usernames, and when they work.
pub fn person_form(
    title: String,
    person: &Person,
    accept: impl FnMut(&mut State, Person) -> bool + 'static,
) -> LinesForm<Person> {
    let emails = person.emails.join(" ");
    let usernames: Vec<String> = person.usernames.iter().map(Username::typed).collect();
    let shown = usernames.join(", ");
    let left = person.left.map(|day| day.to_string()).unwrap_or_default();
    let days = person.work.days().unwrap_or_default();
    let hours = person.work.hours_per_day.map(|h| h.to_string()).unwrap_or_default();
    let away = text::join(&person.away, ", ");
    let values = [
        person.handle.as_str(),
        &person.name,
        &emails,
        &shown,
        &days,
        &hours,
        &away,
        &left,
    ];
    let had = person.usernames.clone();
    let as_shown = shown.clone();
    let read = move |given: &[String]| read_person(given, &had, &as_shown).map_err(|why| why.to_string());
    LinesForm::new(title, &PERSON, &values, read, accept)
}

/// `had`: their usernames when it opened, which were put in the form as `shown`.
fn read_person(given: &[String], had: &[Username], shown: &str) -> Result<Option<Person>, PersonError> {
    let given = |n: usize| given.get(n).map(String::as_str).unwrap_or_default();
    // Left as they were unless they're changed: one with a comma in it would be read as two.
    let usernames = if given(3) == shown.trim() {
        had.to_vec()
    } else {
        people::parse_usernames(&given(3).split(',').collect::<Vec<_>>())?
    };
    let person = Person {
        work: Work {
            days: people::parse_worked(given(4))?,
            hours_per_day: people::parse_hours(given(5))?,
        },
        away: people::parse_away(given(6))?,
        left: people::parse_left(given(7))?,
        handle: given(0).to_owned(),
        name: given(1).to_owned(),
        emails: words(given(2)),
        usernames,
        ..Person::default()
    };
    people::parse_form(&people::form(&person))
}

/// What's typed of a team: its name, members, and leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamTyped {
    pub name: String,
    pub members: Vec<String>,
    pub leads: Vec<String>,
}

pub fn team_form(
    title: String,
    team: &Team,
    accept: impl FnMut(&mut State, TeamTyped) -> bool + 'static,
) -> LinesForm<TeamTyped> {
    let (members, leads) = (text::join(&team.members, " "), text::join(&team.leads, " "));
    let read = |given: &[String]| {
        let given = |n: usize| given.get(n).map(|s| s.to_lowercase()).unwrap_or_default();
        let who = |n| -> Vec<String> {
            let typed = given(n).replace(',', " ");
            typed
                .split_whitespace()
                .map(|w| w.trim_start_matches('@').to_owned())
                .collect()
        };
        if given(0).is_empty() {
            return Err("a team needs a name".to_owned());
        }
        Ok(Some(TeamTyped {
            name: given(0),
            members: who(1),
            leads: who(2),
        }))
    };
    LinesForm::new(title, &TEAM, &[&team.name, &members, &leads], read, accept)
}

impl<T> LinesForm<T> {
    fn new(
        title: String,
        names: &'static [(&'static str, &'static str)],
        values: &[&str],
        read: impl Fn(&[String]) -> Result<Option<T>, String> + 'static,
        accept: impl FnMut(&mut State, T) -> bool + 'static,
    ) -> LinesForm<T> {
        LinesForm {
            title,
            names,
            // What names it is seldom what's to be changed.
            at: usize::from(values.first().is_some_and(|name| !name.is_empty())),
            fields: values.iter().map(|value| Typed::line(value)).collect(),
            was: values.iter().map(|value| (*value).to_owned()).collect(),
            leaving: Leaving::default(),
            feedback: String::new(),
            read: Box::new(read),
            accept: Box::new(accept),
        }
    }

    fn save(&mut self, state: &mut State) -> Step {
        let given: Vec<String> = self.fields.iter().map(|f| f.text().trim().to_owned()).collect();
        match (self.read)(&given) {
            Ok(Some(read)) => {
                if (self.accept)(state, read) {
                    return Step::Close;
                }
            }
            Ok(None) => {}
            Err(why) => self.feedback = why,
        }
        Step::Stay
    }
}

impl<T> Layer for LinesForm<T> {
    fn typing(&self) -> bool {
        true
    }

    fn unsaved(&self) -> bool {
        self.fields.iter().zip(&self.was).any(|(f, was)| f.text() != *was)
    }

    fn refresh(&mut self, _: &mut State, top: bool) -> Step {
        closes(top && self.leaving.agreed())
    }

    fn draw(&mut self, _: &State, canvas: &mut Canvas<'_>) {
        let many = cells(self.names.len());
        let area = canvas.dialog(80, many + 4, &self.title);
        for (n, ((name, hint), y)) in self.names.iter().zip(area.y..area.bottom()).enumerate() {
            let focused = n == self.at;
            canvas.label(area.x, y, 9, name, focused);
            let place = Rect {
                x: area.x + 9,
                y,
                width: area.width.saturating_sub(9),
                height: 1,
            };
            self.fields
                .get_mut(n)
                .into_iter()
                .for_each(|f| f.draw_line(canvas, place, n, focused, hint));
        }
        let rest = Rect {
            y: area.y + many + 1,
            height: area.height.saturating_sub(many + 1),
            ..area
        };
        canvas.paragraph(rest, Line::styled(Style::WRONG, &self.feedback), canvas.theme.text());
        let hint = "tab moves on · enter or ctrl+s saves · escape cancels";
        canvas.keys(area, hint);
    }

    fn key(&mut self, state: &mut State, key: Key) -> Step {
        let many = self.names.len();
        match key {
            Key::ESCAPE if self.unsaved() => {
                self.leaving
                    .ask(state, "Close without saving?", "What you've typed will be lost.");
            }
            Key::ESCAPE => return Step::Close,
            Key::ENTER | Key(Modifiers::CTRL, Code::Char('s')) => return self.save(state),
            Key::TAB | Key::DOWN => self.at = (self.at + 1) % many,
            Key::BACK_TAB | Key::UP => self.at = (self.at + many - 1) % many,
            _ => {
                if let Some(field) = self.fields.get_mut(self.at) {
                    field.key(key);
                }
            }
        }
        Step::Stay
    }

    fn click(&mut self, _: &mut State, hit: &Hit) -> Step {
        if let Hit::Text { field, column, .. } = hit {
            self.at = *field;
            self.fields
                .get_mut(*field)
                .into_iter()
                .for_each(|f| f.pointed_at(0, *column));
        }
        Step::Stay
    }

    fn paste(&mut self, _: &mut State, text: &str) {
        self.fields.get_mut(self.at).into_iter().for_each(|f| f.insert(text));
    }
}
