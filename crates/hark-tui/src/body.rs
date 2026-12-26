//! The editor for an item's body. Saving runs the same checks as every other change, and one that's
//! refused keeps the editor open with your text in it.

use ratatui::layout::Rect;

use super::{
    canvas::{Canvas, Hit},
    dialogs::{Choices, Leaving, Pick, people_like},
    edit_text::{Ask, Mode, Typed, markdown},
    frame::{Modes, Tell, frame_in, prompt},
    keys::{Code, Key, Modifiers},
    state::{Layer, Opened, State, Step, Wheel},
    theme::Behind,
};
use hark_core::{
    change::ops::{self, Part},
    change::request::{Question, Reply, Request},
    config::Editor,
    format::item::ItemId,
    keys::Edit,
    plan::Item,
    plan::search::Words,
    show::style::Line,
};

const HINT: &str = "The body only. The '# id: title' heading and the '- Requires:' line are rewritten from the frontmatter when \
                    you save. Type @ to mention someone, or : for an emoji; tab completes. ctrl+s saves, escape closes.";
const VIM_HINT: &str = "The body only. The '# id: title' heading and the '- Requires:' line are rewritten from the frontmatter \
                        when you save. In insert mode, type @ to mention someone, or : for an emoji; tab completes. :w saves, :q \
                        closes, :wq does both, and :q! drops your changes. / and :s look for plain text, not a pattern.";

pub struct BodyEditor {
    id: ItemId,
    opened: Opened,
    /// Its heading when it was opened and what that is now, if it has another id since.
    heading: Option<(String, String)>,
    title: String,
    /// The body as it was when the editor opened, or was last saved.
    was: String,
    area: Typed,
    /// Ways to finish the handle or the emoji being typed.
    choices: Choices,
    /// What someone chose to do about a change made on disk meanwhile.
    answer: std::rc::Rc<std::cell::RefCell<Option<Merge>>>,
    leaving: Leaving,
}

/// How many emoji are listed for a name, and the newest that most terminals have a picture of.
const EMOJI_SHOWN: usize = 30;
const EMOJI_UP_TO: emojis::UnicodeVersion = emojis::UnicodeVersion::new(15, 1);

/// The emoji with a name like this, each with its names, the likeliest first.
fn emoji_like(typed: &str) -> Vec<(String, String)> {
    let words = Words::new(&typed.replace(['_', '-'], " "));
    let rate = |near: bool| {
        let each = emojis::iter()
            .filter(|e| e.unicode_version() <= EMOJI_UP_TO)
            .filter_map(|e| {
                let begins = e.shortcodes().any(|s| s.starts_with(typed));
                // By the short name people type, then by what Unicode calls it.
                let named = e
                    .shortcodes()
                    .map(|s| words.rate(&s.replace('_', " "), near))
                    .max()
                    .unwrap_or(0);
                let rate = (
                    e.shortcodes().any(|s| s == typed),
                    begins,
                    named.max(words.rate(e.name(), near) / 2),
                );
                (begins || rate.2 > 0).then_some((std::cmp::Reverse(rate), e))
            });
        let mut found: Vec<_> = each.collect();
        found.sort_by_key(|(rate, _)| *rate); // of those alike, in Unicode's order
        found
    };
    let sure = rate(false);
    let found = if sure.is_empty() { rate(true) } else { sure };
    let about = |e: &emojis::Emoji| {
        e.shortcode()
            .map_or_else(|| e.name().to_owned(), |s| format!(":{s}:  {}", e.name()))
    };
    found
        .into_iter()
        .take(EMOJI_SHOWN)
        .map(|(_, e)| (e.to_string(), about(e)))
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Keep {
    Both,
    Mine,
    Theirs,
}

/// What to do about a body that was changed elsewhere meanwhile.
struct Merge {
    keep: Keep,
    both: String,
    theirs: String,
}

fn editing(item: &Item) -> String {
    format!("Editing {}: {}", item.id, item.title)
}

/// A body to edit, and the line to begin on: the first after its heading, or an empty one put there for that if there's
/// nothing or another heading.
fn with_place(body: &str) -> (String, usize) {
    let lines: Vec<&str> = body.split('\n').collect();
    let is_heading = |line: Option<&&str>| line.is_some_and(|l| l.starts_with('#'));
    if !is_heading(lines.first()) {
        return (body.to_owned(), 0);
    }
    let first = (1..lines.len()).find(|n| lines.get(*n).is_some_and(|l| !l.trim().is_empty()));
    match first {
        Some(line) if !is_heading(lines.get(line)) => (body.to_owned(), line),
        _ => {
            let heading = lines.first().copied().unwrap_or_default();
            let rest = body.get(heading.len() + gap(body).len()..).unwrap_or_default();
            (format!("{heading}{PLACE}{rest}"), 2)
        }
    }
}

/// What's between a body's first line and the next that has anything on it.
fn gap(body: &str) -> &str {
    let from = body.find('\n').unwrap_or(body.len());
    let after = body.get(from..).unwrap_or_default();
    let blank = after.split_inclusive('\n').take_while(|l| l.trim().is_empty());
    after.get(..blank.map(str::len).sum()).unwrap_or_default()
}

/// What's between a heading and the next with an empty line to type on.
const PLACE: &str = "\n\n\n\n";

impl BodyEditor {
    pub fn open(state: &mut State, id: &ItemId) {
        let Some(item) = state.plan().get(id) else {
            return;
        };
        let was = match ops::text_of(state.plan(), item, &Part::Body) {
            Ok(was) => was,
            Err(why) => return state.error(format!("Can't edit {id}: {why}")),
        };
        let vim = state.plan().config.editor() == Editor::Vim;
        let (shown, line) = with_place(&was);
        // As in vim, what ends the last line isn't another line.
        let text = Typed::lines(if vim {
            shown.strip_suffix('\n').unwrap_or(&shown)
        } else {
            &shown
        });
        let text = text.starting_at(line);
        let text = text.with_copied(state.copied.clone());
        let editor = BodyEditor {
            id: id.clone(),
            opened: Opened::new(item),
            heading: None,
            title: editing(item),
            area: if vim { text.with_vim() } else { text },
            was,
            choices: Choices::default(),
            answer: std::rc::Rc::default(),
            leaving: Leaving::default(),
        };
        state.open(editor);
    }

    /// The body as it's typed, as `was` has it.
    fn typed(&self) -> String {
        let text = format!("{}\n", self.area.text().trim_matches('\n'));
        // What was there before the place to type, if nothing was typed in it.
        let gap = gap(&self.was);
        let text = match text.split_once('\n') {
            Some((heading, rest)) if self.was.lines().next() == Some(heading) && text.contains(PLACE) => rest
                .strip_prefix(PLACE.get(1..).unwrap_or_default())
                .filter(|rest| rest.starts_with('#'))
                .map(|rest| format!("{heading}{gap}{rest}")),
            _ => None,
        }
        .unwrap_or(text);
        // Nor are empty lines at either end anything typed.
        if text.trim_matches('\n') == self.was.trim_matches('\n') {
            return self.now(&self.was);
        }
        self.now(&text)
    }

    /// A text of the body's with the heading that goes with its id now.
    fn now(&self, text: &str) -> String {
        match &self.heading {
            Some((before, now)) => text
                .split('\n')
                .map(|l| {
                    l.strip_suffix(before)
                        .map_or_else(|| l.to_owned(), |typed| format!("{typed}{now}"))
                })
                .collect::<Vec<_>>()
                .join("\n"),
            None => text.to_owned(),
        }
    }

    fn changed(&self) -> bool {
        self.typed() != self.was
    }

    /// The part of a handle typed after an @, if the cursor is at the end of one.
    fn mention(&self) -> Option<String> {
        let before = self.area.before_cursor();
        let (said, typed) = before.rsplit_once('@')?;
        let starts = said
            .chars()
            .next_back()
            .is_none_or(|c| c.is_whitespace() || matches!(c, '(' | '['));
        let handle = typed
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'));
        (starts && handle).then(|| typed.to_owned())
    }

    /// The part of an emoji's name typed after a colon, if the cursor is at the end of one. It's only a
    /// way to choose one: what's typed stays as typed unless one is.
    fn emoji(&self) -> Option<String> {
        let before = self.area.before_cursor();
        let (said, typed) = before.strip_suffix(':').unwrap_or(before).rsplit_once(':')?;
        let starts = said
            .chars()
            .next_back()
            .is_none_or(|c| c.is_whitespace() || matches!(c, '(' | '['));
        let name = typed.len() > 1
            && typed
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+'));
        (starts && name).then(|| before.get(said.len()..).unwrap_or_default().to_owned())
    }

    fn look(&mut self, state: &State) {
        // Names are only chosen from while they're being typed.
        if self.area.mode().is_some_and(|m| m != Mode::Insert) {
            return self.choices.set(Vec::new());
        }
        let people = || self.mention().map(|m| people_like(state, &m));
        let found = self
            .emoji()
            .map(|e| emoji_like(e.trim_matches(':')))
            .or_else(people)
            .unwrap_or_default();
        self.choices.set(found);
    }

    /// Save over a change someone else made meanwhile: with it, where the two don't touch the same lines;
    /// else ask. The frontmatter is theirs, since only the body is edited here.
    fn save(&mut self, state: &mut State) {
        if !self.changed() {
            return state.tell("No change.");
        }
        let typed = self.typed();
        let item = self.opened.name.clone();
        let request = Request::Write {
            item: item.into(),
            part: Part::Body,
            text: typed.as_str().into(),
            was: Some(self.was.as_str().into()),
            create: false,
        };
        match state.apply(&request) {
            Some(Reply::Done(_)) => self.saved(state, &typed),
            Some(Reply::Question(Question::Versions { both, theirs })) => self.choose(state, both, theirs),
            _ => {}
        }
    }

    fn choose(&self, state: &mut State, both: String, theirs: String) {
        let answer = self.answer.clone();
        let options = [
            (Keep::Both, "Edit both versions together"),
            (Keep::Mine, "Keep mine, and replace what's on disk"),
            (Keep::Theirs, "Take what's on disk, and lose mine"),
        ];
        let options = options.into_iter().map(|(k, said)| (k, said.to_owned())).collect();
        state.open(
            Pick::new(
                "The file changed on disk, in the same places as your text",
                options,
                None,
                move |_, keep| {
                    *answer.borrow_mut() = Some(Merge {
                        keep,
                        both: both.clone(),
                        theirs: theirs.clone(),
                    });
                },
            )
            .enter("goes on"),
        );
    }

    fn show(&mut self, text: &str) {
        let shown = if self.area.mode().is_some() {
            text.strip_suffix('\n').unwrap_or(text)
        } else {
            text
        };
        self.area.replace_all(shown);
    }

    /// Close, and keep what was copied for the next one.
    fn close(&self, state: &mut State) -> Step {
        state.copied = self.area.copied().clone();
        Step::Close
    }

    /// Do what `:w`, `:q`, and the like ask.
    fn answer_vim(&mut self, state: &mut State, ask: Ask) -> Step {
        match ask {
            Ask::Save => self.save(state),
            Ask::Discard => return self.close(state),
            Ask::Close if self.changed() => self.area.say("Not saved: :w saves, and :q! drops your changes"),
            Ask::Close => return self.close(state),
            Ask::SaveAndClose => {
                if self.changed() {
                    self.save(state);
                }
                if !self.changed() {
                    return self.close(state);
                }
            }
        }
        Step::Stay
    }

    /// Show what was saved: with someone else's change, and with what follows from the frontmatter, such as
    /// the heading, put back.
    fn saved(&mut self, state: &mut State, typed: &str) {
        let plan = state.plan().clone();
        let Some(item) = plan.get(&self.id) else {
            return;
        };
        let Ok(now) = ops::text_of(&plan, item, &Part::Body) else {
            return;
        };
        if typed != now {
            self.show(&now);
            let heading = format!("# {}: {}", item.id, item.title);
            if !typed.lines().any(|l| l.trim_end().ends_with(&heading)) {
                state.warn(format!(
                    "The first heading is the item's title: change it with {}.",
                    state.key_for(Edit::Title)
                ));
            }
        }
        self.was = now;
    }
}

impl Layer for BodyEditor {
    fn fills(&self) -> bool {
        true
    }

    fn typing(&self) -> bool {
        true
    }

    fn masks(&self) -> bool {
        self.area.mode().is_some()
    }

    fn unsaved(&self) -> bool {
        self.changed()
    }

    /// Back in front, perhaps with an answer.
    fn refresh(&mut self, state: &mut State, top: bool) -> Step {
        let plan = state.plan().clone();
        // If it's gone, the text stays here, and saving says why it can't be.
        if let Some(item) = self.opened.now(&plan, &self.id) {
            if item.id != self.id {
                state.warn(format!("{} is {} now.", self.id, item.id));
                let heading = |id: &ItemId| format!("# {id}: {}", item.title);
                let before = self
                    .heading
                    .take()
                    .map_or_else(|| heading(&self.id), |(first, _)| first);
                self.was = self.was.replacen(&heading(&self.id), &heading(&item.id), 1);
                self.heading = Some((before, heading(&item.id)));
                self.id = item.id.clone();
            }
            (self.opened, self.title) = (Opened::new(item), editing(item));
        }
        if top && self.leaving.agreed() {
            return self.close(state);
        }
        let answer = if top { self.answer.borrow_mut().take() } else { None };
        match answer {
            Some(Merge {
                keep: Keep::Mine,
                theirs,
                ..
            }) => {
                self.was = theirs;
                self.save(state);
            }
            Some(Merge { keep, both, theirs }) => {
                self.show(if keep == Keep::Both { &both } else { &theirs });
                self.was = theirs;
            }
            None => {}
        }
        Step::Stay
    }

    fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>) {
        let mode = self.area.mode();
        let save = Tell::Key(Key(Modifiers::CTRL, Code::Char('s')), "Save");
        let tell: &[Tell] = match mode {
            None => &[save, Tell::Key(Key::ESCAPE, "Close")],
            Some(Mode::Normal) => &[
                Tell::Typed(":w", "Save"),
                Tell::Typed(":q", "Close"),
                Tell::Typed(":wq", "Save and close"),
            ],
            Some(_) => &[save, Tell::Key(Key::ESCAPE, "Normal mode")],
        };
        let modes = mode.map(|mode| Modes {
            mode,
            half: self.area.half(),
            said: self.area.said(),
        });
        let area = frame_in(state, canvas, &self.title, "", tell, modes.as_ref());
        let theme = canvas.theme;
        let hint = Rect {
            x: area.x + 1,
            width: area.width.saturating_sub(2),
            ..area
        };
        let used = if area.height > 12 {
            let said = if mode.is_some() { VIM_HINT } else { HINT };
            canvas.paragraph(hint, Line::plain(said), theme.faint())
        } else {
            0
        };
        let listed = self.choices.height().min(7);
        let room = area.height.saturating_sub(used);
        let words = Rect {
            y: area.y + used,
            height: room - listed.min(room),
            ..area
        };
        self.area
            .draw(canvas, words, 0, |line, fenced| markdown(line, fenced, &theme));
        if listed > 0 {
            let list = Rect {
                x: area.x + 4,
                y: words.bottom(),
                width: area.width.saturating_sub(8).min(60),
                height: area.bottom() - words.bottom(),
            };
            canvas.blank(list, Behind::Raised);
            self.choices.draw(canvas, list, 1);
        }
        if let Some((kind, line)) = self.area.prompt() {
            prompt(canvas, kind, line);
        }
    }

    fn key(&mut self, state: &mut State, key: Key) -> Step {
        match key {
            Key(Modifiers::CTRL, Code::Char('s')) => self.save(state),
            Key::ESCAPE if self.area.mode().is_none() && !self.changed() => return self.close(state),
            Key::ESCAPE if self.area.mode().is_none() => {
                self.leaving
                    .ask(state, "Close without saving?", "Your changes to the body will be lost.");
            }
            Key::TAB if !self.choices.is_empty() => {
                let chosen = self.choices.chosen().unwrap_or_default().to_owned();
                if let Some(typed) = self.emoji() {
                    self.area.complete(typed.len(), &chosen);
                } else if let Some(typed) = self.mention() {
                    self.area.complete(typed.len(), &format!("{chosen} "));
                }
                self.choices.set(Vec::new());
            }
            _ if self.choices.moved(key) => {}
            _ => {
                self.area.key(key);
                self.look(state);
                if let Some(ask) = self.area.asked() {
                    return self.answer_vim(state, ask);
                }
            }
        }
        Step::Stay
    }

    fn click(&mut self, state: &mut State, hit: &Hit) -> Step {
        match hit {
            Hit::Text { line, column, .. } => {
                self.area.pointed_at(*line, *column);
                self.look(state);
            }
            Hit::Row { row, .. } => {
                self.choices.clicked(*row);
                return self.key(state, Key::TAB);
            }
            _ => {}
        }
        Step::Stay
    }

    fn wheel(&mut self, _: &mut State, down: bool, _: Wheel) {
        self.area.wheel(down);
    }

    fn paste(&mut self, state: &mut State, text: &str) {
        self.area.insert(text);
        self.look(state);
    }
}
