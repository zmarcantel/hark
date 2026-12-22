//! The editor for an item's body. Saving runs the same checks as every other change, and one that's
//! refused keeps the editor open with your text in it.

use ratatui::layout::Rect;

use super::{
    canvas::{Canvas, Hit},
    dialogs::{Choices, Confirm, Pick, people_like},
    edit_text::{Typed, markdown},
    frame::{Tell, frame},
    keys::{Code, Key, Modifiers},
    state::{Layer, Opened, State, Step, Wheel},
};
use hark_core::{
    change::ops::{self, Part},
    change::request::{Question, Reply, Request},
    format::item::ItemId,
    keys::Edit,
    plan::Item,
    plan::search::Words,
    show::style::Line,
};

const HINT: &str = "The body only. The '# id: title' heading and the '- Requires:' line are rewritten from the frontmatter when \
                    you save. Type @ to mention someone, or : for an emoji; tab completes. Ctrl+S saves, Escape closes.";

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
    answer: std::rc::Rc<std::cell::RefCell<Option<Answer>>>,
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

enum Answer {
    Leave,
    Merge { keep: Keep, both: String, theirs: String },
}

fn editing(item: &Item) -> String {
    format!("Editing {}: {}", item.id, item.title)
}

impl BodyEditor {
    pub fn open(state: &mut State, id: &ItemId) {
        let Some(item) = state.plan().get(id) else {
            return;
        };
        let was = match ops::text_of(state.plan(), item, &Part::Body) {
            Ok(was) => was,
            Err(why) => return state.error(format!("Can't edit {id}: {why}")),
        };
        let editor = BodyEditor {
            id: id.clone(),
            opened: Opened::new(item),
            heading: None,
            title: editing(item),
            area: Typed::lines(&was),
            was,
            choices: Choices::default(),
            answer: std::rc::Rc::default(),
        };
        state.open(editor);
    }

    /// The body as it's typed, as `was` has it.
    fn typed(&self) -> String {
        self.now(&format!("{}\n", self.area.text().trim_matches('\n')))
    }

    /// A text of the body's with the heading that goes with its id now.
    fn now(&self, text: &str) -> String {
        match &self.heading {
            Some((before, now)) => text
                .split('\n')
                .map(|l| if l == before { now } else { l })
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
        state.open(Pick::new(
            "The file changed on disk, in the same places as your text",
            options,
            None,
            move |_, keep| {
                *answer.borrow_mut() = Some(Answer::Merge {
                    keep,
                    both: both.clone(),
                    theirs: theirs.clone(),
                });
            },
        ));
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
            self.area.replace_all(&now);
            let heading = format!("# {}: {}", item.id, item.title);
            if !typed.lines().any(|l| l.trim_end() == heading) {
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
        let answer = if top { self.answer.borrow_mut().take() } else { None };
        match answer {
            Some(Answer::Leave) => return Step::Close,
            Some(Answer::Merge {
                keep: Keep::Mine,
                theirs,
                ..
            }) => {
                self.was = theirs;
                self.save(state);
            }
            Some(Answer::Merge { keep, both, theirs }) => {
                self.area.replace_all(if keep == Keep::Both { &both } else { &theirs });
                self.was = theirs;
            }
            None => {}
        }
        Step::Stay
    }

    fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>) {
        let area = frame(
            state,
            canvas,
            &self.title,
            "",
            &[
                Tell::Key(Key(Modifiers::CTRL, Code::Char('s')), "Save"),
                Tell::Key(Key::ESCAPE, "Close"),
            ],
        );
        let theme = canvas.theme;
        let hint = Rect {
            x: area.x + 1,
            width: area.width.saturating_sub(2),
            ..area
        };
        let used = if area.height > 12 {
            canvas.paragraph(hint, Line::plain(HINT), theme.faint())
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
            canvas.blank(list, theme.raised);
            self.choices.draw(canvas, list, 1);
        }
    }

    fn key(&mut self, state: &mut State, key: Key) -> Step {
        match key {
            Key(Modifiers::CTRL, Code::Char('s')) => self.save(state),
            Key::ESCAPE if !self.changed() => return Step::Close,
            Key::ESCAPE => {
                let answer = self.answer.clone();
                state.open(Confirm::new(
                    "Close without saving?",
                    "Your changes to the body will be lost.",
                    move |_, yes| {
                        if yes {
                            *answer.borrow_mut() = Some(Answer::Leave);
                        }
                    },
                ));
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
