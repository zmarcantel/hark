//! Dialogs with more than one thing to fill in: an item to choose, a new item, a person.

use std::collections::BTreeSet;

use ratatui::{layout::Rect, style::Style as Drawn};
use strum::VariantArray;

use super::{
    canvas::{Canvas, Hit, cells},
    dialogs::people_like,
    edit_text::Typed,
    keys::{Code, Key, Modifiers},
    list::List,
    state::{Layer, State, Step},
};
use hark_core::{
    change::ops::{NewItem, words},
    format::item::{ItemId, Kind},
    people::{self, ME, Person, Username},
    plan::search::{In, Words},
    plan::{Item, Plan},
    show::style::{Line, Style},
    text,
};

/// Uses what a form holds. Whether it was taken; if not, the form stays.
type Taken<T> = Box<dyn FnMut(&mut State, T) -> bool>;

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
/// like an id may be a word too, such as "add", so one with no digit in it comes last.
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
        let at = if typed.contains(|c: char| c.is_ascii_digit()) {
            0
        } else {
            found.len()
        };
        found.insert(at, item.id.clone());
    }
    found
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
        let area = canvas.dialog(80, cells(ROWS) + 3, &self.prompt);
        let room = Rect {
            height: area.height.saturating_sub(2),
            ..area
        };
        self.found
            .draw(state.plan(), canvas, room, 0, true, "words from it, or an id");
        let faint = canvas.theme.faint();
        canvas.text(area.x, area.bottom().saturating_sub(1), area.width, self.hint, faint);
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

    /// The one so many after it, round from the last to the first.
    fn after(self, by: isize) -> Field {
        let many = Field::VARIANTS.len().cast_signed();
        let at = (self.row().cast_signed() + by).rem_euclid(many).cast_unsigned();
        Field::VARIANTS.get(at).copied().unwrap_or(self)
    }
}

/// A new item: its title, kind and parent, and whatever else is known already.
pub struct NewForm {
    fields: Vec<Typed>,
    kind: Kind,
    under: ItemBox,
    at: Field,
    accept: Taken<NewItem>,
}

impl NewForm {
    pub fn new(under: ItemBox, accept: impl FnMut(&mut State, NewItem) -> bool + 'static) -> NewForm {
        NewForm {
            fields: vec![Typed::line(""); Field::VARIANTS.len()],
            kind: Kind::Task,
            under,
            at: Field::Title,
            accept: Box::new(accept),
        }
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
        let one = |n| Some(self.given(n)).filter(|t| !t.is_empty());
        let item = NewItem {
            kind: self.kind,
            parent: self.under.value(state.plan()),
            estimate: one(Field::Estimate),
            due: one(Field::Due),
            labels: self.given(Field::Labels),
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

    fn go(&mut self, state: &State, to: Field) {
        if self.at == Field::Under && to != Field::Under {
            self.under.settle(state.plan());
        }
        self.at = to;
        if to == Field::Under {
            self.under.list(state.plan());
        }
    }

    /// Who's being typed, shown faintly after it: right takes it. How much of what's typed it replaces, the
    /// handle, and what's shown: the rest of the handle, or, found some other way, who and why.
    fn suggestion(&self, state: &State) -> Option<(usize, String, String)> {
        if !matches!(self.at, Field::Assignees | Field::Owner) {
            return None;
        }
        let text = self.fields.get(self.at.row())?.text();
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
}

impl Layer for NewForm {
    fn typing(&self) -> bool {
        true
    }

    fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>) {
        let rows = cells(Field::VARIANTS.len()) + self.under.height() - 1;
        let area = canvas.dialog(80, rows + 4, "New item");
        let theme = canvas.theme;
        let suggestion = self.suggestion(state);
        let mut y = area.y;
        for &field in Field::VARIANTS {
            if y >= area.bottom() {
                break;
            }
            let (focused, hint) = (field == self.at, field.hint());
            let (label, x) = if field == Field::Title {
                ("", area.x)
            } else {
                (field.label(), area.x + 11)
            };
            canvas.text(
                area.x,
                y,
                11,
                label,
                if focused {
                    theme.strong(theme.accent)
                } else {
                    theme.faint()
                },
            );
            let place = Rect {
                x,
                y,
                width: area.right().saturating_sub(x),
                height: 1,
            };
            match field {
                Field::Kind => {
                    let mut x = place.x + 1;
                    for kind in [Kind::Task, Kind::Milestone, Kind::Decision] {
                        let style = match (kind == self.kind, focused) {
                            (true, true) => theme.strong(theme.raised).bg(theme.accent),
                            (true, false) => theme.strong(theme.text).bg(theme.lines),
                            _ => theme.faint(),
                        };
                        let used = canvas.text(
                            x,
                            y,
                            place.right().saturating_sub(x),
                            &format!(" {} ", kind.word()),
                            style,
                        );
                        canvas.hit(
                            Rect {
                                x,
                                y,
                                width: used,
                                height: 1,
                            },
                            Hit::Kind(kind),
                        );
                        x += used + 1;
                    }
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
                            canvas.text(
                                at,
                                y,
                                place.right().saturating_sub(at),
                                rest,
                                Drawn::new().fg(theme.dim),
                            );
                        }
                    }
                }
            }
            y += if field == Field::Title { 2 } else { 1 };
        }
        let hint = "tab moves on · enter or ctrl+s creates · escape cancels";
        if y + 1 < area.bottom() {
            canvas.text(area.x, area.bottom().saturating_sub(1), area.width, hint, theme.faint());
        }
    }

    fn key(&mut self, state: &mut State, key: Key) -> Step {
        let plan = state.plan().clone();
        match (key, self.at) {
            (Key::ESCAPE, _) => return Step::Close,
            (Key(Modifiers::CTRL, Code::Char('s')), _) => return self.make(state),
            (Key::TAB, at) => self.go(state, at.after(1)),
            (Key::BACK_TAB, at) => self.go(state, at.after(-1)),
            // The first enter there picks from its list: creating at once would hide what it picked.
            (Key::ENTER, Field::Under) if self.under.settle(&plan) => {}
            (Key::ENTER, _) => return self.make(state),
            (Key::LEFT | Key::RIGHT | Key::SPACE, Field::Kind) => {
                let kinds = [Kind::Task, Kind::Milestone, Kind::Decision];
                let here = kinds.iter().position(|k| *k == self.kind).unwrap_or(0);
                let by = if key == Key::LEFT { 2 } else { 1 };
                self.kind = kinds.get((here + by) % 3).copied().unwrap_or(Kind::Task);
            }
            (Key(Modifiers::NONE, Code::Char(first @ ('t' | 'm' | 'd'))), Field::Kind) => {
                self.kind = [Kind::Task, Kind::Milestone, Kind::Decision]
                    .into_iter()
                    .find(|k| k.word().starts_with(first))
                    .unwrap_or(self.kind);
            }
            (Key::DOWN, at) if at != Field::Under => self.go(state, at.after(1)),
            (Key::UP, at) if at != Field::Under => self.go(state, at.after(-1)),
            (_, Field::Under) => {
                self.under.key(&plan, key);
            }
            (key, at) => {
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
                    self.go(state, to);
                }
                self.fields
                    .get_mut(*field)
                    .into_iter()
                    .for_each(|f| f.pointed_at(0, *column));
            }
            Hit::Row { row, .. } => self.under.clicked(state.plan(), *row),
            Hit::Kind(kind) => {
                self.go(state, Field::Kind);
                self.kind = *kind;
            }
            _ => {}
        }
        Step::Stay
    }

    fn paste(&mut self, state: &mut State, text: &str) {
        if self.at == Field::Under {
            self.under.paste(state.plan(), text);
        } else if let Some(field) = self.fields.get_mut(self.at.row()) {
            field.insert(text);
        }
    }
}

// -- a person --------------------------------------------------------------------------------------

const PERSON: [(&str, &str); 4] = [
    ("Handle", "what items call them: ana, j-smith"),
    ("Name", "Ana Silva"),
    ("Emails", "the addresses they commit with, separated by spaces"),
    ("Username", "elsewhere: ana, or github=ana, slack=ana.r"),
];

/// Someone's handle, name, emails, and usernames.
pub struct PersonForm {
    title: String,
    fields: Vec<Typed>,
    at: usize,
    feedback: String,
    /// Their usernames when it opened, and as they were put in the form.
    usernames: (Vec<Username>, String),
    accept: Taken<Person>,
}

impl PersonForm {
    pub fn new(title: String, person: &Person, accept: impl FnMut(&mut State, Person) -> bool + 'static) -> PersonForm {
        let emails = person.emails.join(" ");
        let usernames: Vec<String> = person.usernames.iter().map(Username::typed).collect();
        let usernames = usernames.join(", ");
        let values = [person.handle.as_str(), &person.name, &emails, &usernames];
        PersonForm {
            title,
            at: usize::from(!person.handle.is_empty()),
            fields: values.map(Typed::line).into(),
            feedback: String::new(),
            usernames: (person.usernames.clone(), usernames),
            accept: Box::new(accept),
        }
    }

    fn save(&mut self, state: &mut State) -> Step {
        let given = |n: usize| {
            self.fields
                .get(n)
                .map(Typed::text)
                .unwrap_or_default()
                .trim()
                .to_owned()
        };
        // Left as they were unless they're changed: one with a comma in it would be read as two.
        let (was, shown) = &self.usernames;
        let usernames = if given(3) == shown.trim() {
            Ok(was.clone())
        } else {
            people::parse_usernames(&given(3).split(',').collect::<Vec<_>>())
        };
        let usernames = match usernames {
            Ok(usernames) => usernames,
            Err(why) => {
                self.feedback = why.to_string();
                return Step::Stay;
            }
        };
        let person = Person {
            handle: given(0),
            name: given(1),
            emails: words(&given(2)),
            usernames,
        };
        match people::parse_form(&people::form(&person)) {
            Ok(Some(person)) => {
                if (self.accept)(state, person) {
                    return Step::Close;
                }
            }
            Ok(None) => {}
            Err(why) => self.feedback = why.to_string(),
        }
        Step::Stay
    }
}

impl Layer for PersonForm {
    fn typing(&self) -> bool {
        true
    }

    fn draw(&mut self, _: &State, canvas: &mut Canvas<'_>) {
        let area = canvas.dialog(80, 8, &self.title);
        let theme = canvas.theme;
        for (n, ((name, hint), y)) in PERSON.iter().zip(area.y..area.bottom()).enumerate() {
            let focused = n == self.at;
            canvas.text(
                area.x,
                y,
                9,
                name,
                if focused {
                    theme.strong(theme.accent)
                } else {
                    theme.faint()
                },
            );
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
            y: area.y + 5,
            height: area.height.saturating_sub(5),
            ..area
        };
        canvas.paragraph(rest, Line::styled(Style::WARN, &self.feedback), Drawn::new());
        let hint = "tab moves on · enter or ctrl+s saves · escape cancels";
        canvas.text(area.x, area.bottom().saturating_sub(1), area.width, hint, theme.faint());
    }

    fn key(&mut self, state: &mut State, key: Key) -> Step {
        let many = PERSON.len();
        match key {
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
