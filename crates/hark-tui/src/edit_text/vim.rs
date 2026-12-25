//! Vim's keys, for those who ask for them: normal, insert, and visual modes, and a line for `:` and `/`. What vim
//! has and this doesn't is refused by name, with whatever comes after it that would have been part of it, so that
//! none of that is taken for something else.

use unicode_segmentation::UnicodeSegmentation;

use super::{At, Copied, TAB, Typed};
use crate::keys::{Code, Key, Modifiers};
use hark_core::text::{slice_to, width};

mod ex;
mod find;
mod objects;
mod walk;

use find::{Letter, Sought, word_here};
use walk::{Class, Walk};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Normal,
    Insert,
    Visual,
    VisualLine,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Normal, Mode::Insert, Mode::Visual, Mode::VisualLine];

    pub fn word(self) -> &'static str {
        match self {
            Mode::Normal => "NORMAL",
            Mode::Insert => "INSERT",
            Mode::Visual => "VISUAL",
            Mode::VisualLine => "VISUAL LINE",
        }
    }
}

/// What's asked of whoever has the text: `:w`, `:q`, and the like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Save,
    /// Unless there's something that isn't saved.
    Close,
    SaveAndClose,
    /// Close, whatever isn't saved.
    Discard,
}

/// Something to say of the last command, until the next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    /// It's one of vim's that isn't here.
    Refused(String),
    Told(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Delete,
    Change,
    Yank,
    /// `>` and `<`.
    In,
    Out,
    /// One of vim's that isn't here, such as `gq`, by its last letter. It waits for its motion all the same.
    Other(char),
}

impl Op {
    fn letter(self) -> char {
        match self {
            Op::Delete => 'd',
            Op::Change => 'c',
            Op::Yank => 'y',
            Op::In => '>',
            Op::Out => '<',
            Op::Other(c) => c,
        }
    }
}

/// The highest count there is: more than a body has of anything, and few enough to do at once.
const MOST: usize = 9_999;

/// What `.` says where there's nowhere to do it.
const CANT_AGAIN: &str = "Can't do that again here";

/// Where a motion went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Went {
    To(At, Reach),
    /// Nowhere it could, which drops an operator that waited for it. The cursor may have moved all the same.
    Failed(At),
}

/// How much of the text a motion takes in, for an operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// Up to it, not with it: `w`, `b`, `h`.
    Before,
    /// Up to it, even if that's only the end of a line: backspace.
    Exactly,
    /// With what's there: `e`, `$`.
    With,
    /// Every line from the cursor's to its: `j`, `G`.
    Lines,
}

/// Something done to the text in insert mode, to be done again.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Did {
    Typed(String),
    /// Backspace, delete, ctrl+w, or ctrl+u.
    Took(Key),
    /// So many bytes before the cursor for something else: a name completed.
    Completed(usize, String),
}

/// How much was chosen in visual mode: so many lines past the first, and so wide in one, or up to this column in
/// the last of several.
#[derive(Debug, Clone, Copy)]
struct Extent {
    mode: Mode,
    lines: usize,
    columns: usize,
}

/// A change, for `.`: its keys but for its count, and what was typed after them.
#[derive(Debug, Clone, Default)]
struct Change {
    count: Option<usize>,
    keys: Vec<Key>,
    typed: Vec<Did>,
    chosen: Option<Extent>,
    /// What it cuts isn't copied.
    quiet: bool,
}

/// The line that `:`, `/`, or `?` is typed in.
#[derive(Debug, Clone)]
struct Prompt {
    kind: char,
    line: Box<Typed>,
}

/// The modes, and whatever's half typed: a count, an operator waiting for its motion, or a key that takes another.
#[derive(Debug, Clone, Default)]
pub struct Vim {
    pub mode: Mode,
    count: Option<usize>,
    /// An operator, with the count typed before it, if one was.
    op: Option<(Op, Option<usize>)>,
    /// A key that another goes with: `g`, `r`, `f`, or, after an operator or in visual mode, `i` or `a`.
    prefix: Option<Key>,
    prompt: Option<Prompt>,
    /// A command that isn't here, being typed: to a copy of the text, to tell where it ends.
    refused: Option<Box<(Typed, Vim)>>,
    /// A register was named, and what it's for comes next.
    named: bool,
    /// The column `j` and `k` keep to, through lines too short for it; past any, after `$`.
    column: Option<usize>,

    /// Every key of the command being typed, as it's shown.
    half: Vec<Key>,
    /// The same without its count, and what that count is, for `.`.
    keys: Vec<Key>,
    counted: Option<usize>,
    /// Whether that command is one that `.` does again, and whether it's one that isn't here.
    changes: bool,
    refuse: bool,
    last: Option<Change>,
    extent: Option<Extent>,
    quiet: bool,

    /// In insert mode: how many times over what's typed goes in, and whether the cursor has been moved since, which
    /// starts another change.
    times: usize,
    moved: bool,

    letter: Option<Letter>,
    sought: Option<Sought>,
    chosen_lines: Option<(usize, usize)>,

    pub ask: Option<Ask>,
    pub said: Option<Said>,
}

fn plain(c: char) -> Key {
    Key(Modifiers::NONE, Code::Char(c))
}

fn ctrl(c: char) -> Key {
    Key(Modifiers::CTRL, Code::Char(c))
}

fn shown(keys: &[Key]) -> String {
    keys.iter()
        .map(|k| k.typed().map_or_else(|| k.to_string(), String::from))
        .collect()
}

impl Vim {
    /// What's typed so far of a command.
    pub fn half(&self) -> String {
        shown(&self.half)
    }

    pub fn prompt(&self) -> Option<(char, &Typed)> {
        self.prompt.as_ref().map(|p| (p.kind, &*p.line))
    }

    fn is_visual(&self) -> bool {
        matches!(self.mode, Mode::Visual | Mode::VisualLine)
    }

    /// Whether a command has begun that hasn't ended.
    fn is_half(&self) -> bool {
        self.count.is_some()
            || self.op.is_some()
            || self.prefix.is_some()
            || self.prompt.is_some()
            || self.refused.is_some()
            || self.named
    }

    /// Where the cursor goes for a place: in normal mode, on a character.
    fn settled(&self, t: &Typed, at: At) -> At {
        if self.mode == Mode::Normal {
            rest(t, at)
        } else {
            t.near(at)
        }
    }

    pub fn key(&mut self, t: &mut Typed, key: Key) {
        self.said = None;
        let Key(held, code) = key;
        match (held, code) {
            // As a terminal sends it, alt with a letter is escape and then that letter; and escape followed by a
            // letter at once may be read as alt.
            (Modifiers { alt: true, .. }, Code::Char(_)) => {
                self.one(t, Key::ESCAPE);
                self.one(t, Key(Modifiers { alt: false, ..held }, code));
            }
            _ if key == ctrl('c') => self.one(t, Key::ESCAPE),
            _ => self.one(t, key),
        }
    }

    fn one(&mut self, t: &mut Typed, key: Key) {
        if let Some(refused) = &mut self.refused {
            self.half.push(key);
            let (text, vim) = &mut **refused;
            vim.key(text, key);
            if vim.mode != Mode::Insert && !vim.is_half() {
                let ended = vim.mode;
                self.refused = None;
                self.refuse = true;
                if !matches!(ended, Mode::Visual | Mode::VisualLine) {
                    self.leave_visual(t);
                }
                self.finish();
            }
            return;
        }
        if self.mode != Mode::Insert {
            self.half.push(key);
        }
        self.run(t, key);
    }

    /// Do what a key does, and if that's the end of a command, keep it for `.`.
    fn run(&mut self, t: &mut Typed, key: Key) {
        let inserting = self.mode == Mode::Insert;
        if inserting {
            self.insert_key(t, key);
        } else {
            self.keys.push(key);
            if self.prompt.is_some() {
                self.prompt_key(t, key);
            } else {
                self.command(t, key);
            }
        }
        t.at = self.settled(t, t.at);
        if !self.is_half() {
            self.finish();
        }
    }

    fn finish(&mut self) {
        let keys = std::mem::take(&mut self.keys);
        let (count, chosen) = (self.counted.take(), self.extent.take());
        if std::mem::take(&mut self.changes) {
            self.last = Some(Change {
                count,
                keys,
                typed: Vec::new(),
                chosen,
                quiet: self.quiet,
            });
        }
        self.quiet = false;
        let half = std::mem::take(&mut self.half);
        if std::mem::take(&mut self.refuse) {
            self.said = Some(Said::Refused(shown(&half)));
        }
    }

    /// Drop what's half typed: something else has moved the cursor, or changed the text.
    pub fn forget(&mut self) {
        (self.count, self.op, self.prefix) = (None, None, None);
        (self.prompt, self.refused, self.column) = (None, None, None);
        (self.changes, self.refuse) = (false, false);
        self.finish();
        self.moved = true;
    }

    fn leave_visual(&mut self, t: &mut Typed) {
        if self.is_visual() {
            self.mode = Mode::Normal;
            t.mark = None;
        }
    }

    /// Take a command that isn't here to its end, without doing it.
    fn swallow(&mut self, t: &Typed, begun: impl FnOnce(&mut Vim)) {
        let mut vim = Vim {
            mode: self.mode,
            op: self.op.take(),
            letter: self.letter,
            sought: self.sought.clone(),
            ..Vim::default()
        };
        self.count = None;
        begun(&mut vim);
        self.refused = Some(Box::new((t.bare(), vim)));
    }

    /// `.`: the last change again, with another count if there's one.
    fn again(&mut self, t: &mut Typed, count: Option<usize>) {
        let Some(last) = self.last.clone() else {
            return;
        };
        self.keys.clear();
        let (at, many, copied) = (t.at, t.lines.len(), t.copied.clone());
        // As much is chosen again, whatever the count.
        self.count = count.filter(|_| last.chosen.is_none()).or(last.count);
        if let Some(chosen) = last.chosen {
            self.choose(t, chosen);
        }
        self.last = None;
        for key in &last.keys {
            self.run(t, *key);
        }
        // With no line to join, the cursor stays.
        if last.chosen.is_some_and(|c| c.mode == Mode::VisualLine) && last.keys == [plain('J')] && t.lines.len() == many
        {
            t.at = at;
        }
        if self.mode == Mode::Insert {
            for did in &last.typed {
                self.put(t, did.clone());
            }
            self.leave_insert(t);
        } else if !last.typed.is_empty() {
            // Vim goes on to take what was typed for commands.
            self.said = Some(Said::Told(CANT_AGAIN.to_owned()));
        }
        if last.quiet {
            t.copied = copied;
        }
        // What came of it is what's done next time: keys that did nothing are left out. What was chosen isn't, though
        // there may have been less of it.
        self.last = Some(match self.last.take() {
            Some(now) => Change {
                chosen: last.chosen,
                quiet: last.quiet,
                ..now
            },
            None => last,
        });
    }

    // -- insert mode ---------------------------------------------------------------------------------

    /// `begun`: what's typed next is part of a change that's remembered already, and taken back with it.
    fn insert(&mut self, t: &mut Typed, begun: bool, times: usize) {
        self.mode = Mode::Insert;
        t.grouped = Some(begun);
        (self.times, self.moved, self.changes) = (times, false, true);
    }

    fn insert_key(&mut self, t: &mut Typed, key: Key) {
        if self.prefix.take().is_some() {
            self.half.push(key);
            self.refuse = true;
            return;
        }
        let Key(held, code) = key;
        if let (Modifiers::NONE | Modifiers::SHIFT, Some(text)) = (
            held,
            match code {
                Code::Enter => Some("\n".to_owned()),
                Code::Tab if held == Modifiers::NONE => Some(TAB.to_owned()),
                Code::Space => Some(" ".to_owned()),
                Code::Char(c) => Some(c.to_string()),
                _ => None,
            },
        ) {
            return self.put(t, Did::Typed(text));
        }
        // Shift with an arrow goes by words, as ctrl does, and chooses nothing.
        let by_word = held == Modifiers::CTRL || held == Modifiers::SHIFT;
        let to = match code {
            _ if key == Key::ESCAPE => return self.leave_insert(t),
            _ if matches!(key, Key::BACKSPACE | Key::DELETE) || [ctrl('w'), ctrl('u')].contains(&key) => {
                return self.put(t, Did::Took(key));
            }
            _ if key == ctrl('h') => return self.put(t, Did::Took(Key::BACKSPACE)),
            _ if key == Key(Modifiers::CTRL, Code::Backspace) => return self.put(t, Did::Took(ctrl('w'))),
            Code::Left if by_word => plain('b'),
            Code::Right if by_word => plain('w'),
            Code::Home if held == Modifiers::CTRL => {
                return self.move_in_insert(t, Went::To(At::default(), Reach::Before));
            }
            Code::End if held == Modifiers::CTRL => return self.move_in_insert(t, Went::To(t.end(), Reach::Before)),
            Code::Left
            | Code::Right
            | Code::Up
            | Code::Down
            | Code::Home
            | Code::End
            | Code::PageUp
            | Code::PageDown
                if held == Modifiers::NONE =>
            {
                key
            }
            _ => {
                self.half = vec![key];
                // These take another key, which isn't to be typed in.
                if ['r', 'v', 'q', 'k', 'x', 'g', 'o'].map(ctrl).contains(&key) {
                    self.prefix = Some(key);
                } else {
                    self.refuse = true;
                }
                return;
            }
        };
        if let Some(went) = self.motion(t, to, None, None) {
            self.moved |= matches!(code, Code::Home | Code::End);
            self.move_in_insert(t, went);
        }
    }

    fn move_in_insert(&mut self, t: &mut Typed, went: Went) {
        let (Went::To(to, _) | Went::Failed(to)) = went;
        self.moved |= to != t.at;
        t.at = to;
    }

    /// Do something to the text in insert mode, and keep it for `.` and for a count.
    fn put(&mut self, t: &mut Typed, did: Did) {
        if did != Did::Took(Key::DELETE) && matches!(did, Did::Took(_)) && t.at == At::default() {
            return;
        }
        self.column = None;
        if std::mem::take(&mut self.moved) {
            t.grouped = Some(false);
            self.times = 1;
            self.last = Some(Change {
                keys: vec![plain('i')],
                ..Change::default()
            });
        }
        put(t, &did);
        let Some(last) = &mut self.last else {
            return;
        };
        match (last.typed.last_mut(), did) {
            (Some(Did::Typed(text)), Did::Typed(more)) => text.push_str(&more),
            (_, did) => last.typed.push(did),
        }
    }

    pub fn pasted(&mut self, t: &mut Typed, text: &str) {
        if let Some(prompt) = &mut self.prompt {
            prompt.line.insert(text);
        } else if self.mode == Mode::Insert {
            (self.prefix, self.half) = (None, Vec::new());
            self.put(t, Did::Typed(text.to_owned()));
        } else {
            // It goes in where the cursor is, and nothing is chosen any more.
            self.forget();
            self.leave_visual(t);
            t.insert(text);
            t.typing = false;
            t.at = rest(t, t.at);
        }
    }

    pub fn completed(&mut self, t: &mut Typed, bytes: usize, text: &str) {
        self.put(t, Did::Completed(bytes, text.to_owned()));
    }

    /// Something else is in the text's place.
    pub fn replaced(&mut self, t: &mut Typed) {
        self.forget();
        self.leave_visual(t);
        if self.mode == Mode::Insert {
            t.grouped = Some(false);
        }
        t.at = self.settled(t, t.at);
    }

    fn leave_insert(&mut self, t: &mut Typed) {
        if self.times > 1 && !self.moved {
            let last = self.last.clone().unwrap_or_default();
            // What opens a line opens one for each.
            let opens = last.keys.first().is_some_and(|k| [plain('o'), plain('O')].contains(k));
            let line = if opens { "\n" } else { "" };
            let more = self.times - 1;
            match last.typed.as_slice() {
                [] if !opens => {}
                [] => t.insert(&line.repeat(more)),
                [Did::Typed(text)] => t.insert(&format!("{line}{text}").repeat(more)),
                several => {
                    for _ in 0..more {
                        if opens {
                            t.insert(line);
                        }
                        several.iter().for_each(|did| put(t, did));
                    }
                }
            }
        }
        (self.times, self.moved, self.column) = (1, false, None);
        self.mode = Mode::Normal;
        (t.grouped, t.typing) = (None, false);
        t.at = before(t, t.at);
    }

    // -- the line at the bottom ----------------------------------------------------------------------

    fn ask_for_line(&mut self, t: &mut Typed, kind: char) {
        let begun = if kind == ':' && self.is_visual() {
            let mark = t.mark.unwrap_or(t.at);
            self.choose_lines(mark, t.at);
            self.leave_visual(t);
            "'<,'>"
        } else {
            ""
        };
        // A count before `:` is so many lines from here on.
        let count = if kind == ':' { self.count.take() } else { None };
        let begun = match count {
            Some(1) => ".".to_owned(),
            Some(n) => format!(".,.+{}", n - 1),
            None => begun.to_owned(),
        };
        self.prompt = Some(Prompt {
            kind,
            line: Box::new(Typed::line(&begun)),
        });
    }

    fn prompt_key(&mut self, t: &mut Typed, key: Key) {
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        let text = prompt.line.text();
        let kind = prompt.kind;
        let taken_back = text.is_empty() && matches!(key, Key::BACKSPACE);
        if key != Key::ENTER && key != Key::ESCAPE && !taken_back {
            prompt.line.key(key);
            return;
        }
        self.prompt = None;
        let op = self.op.take();
        if key != Key::ENTER {
            self.count = None;
            return;
        }
        if kind == ':' {
            // After an operator it's a motion, in vim.
            if op.is_some() {
                self.refuse = true;
            } else {
                self.run_line(t, &text);
            }
            return;
        }
        let count = both(op.and_then(|o| o.1), self.count.take());
        self.counted = count;
        let forward = kind == '/';
        match &mut self.sought {
            Some(sought) if text.is_empty() => sought.forward = forward,
            _ => {
                self.sought = Some(Sought {
                    text,
                    whole: false,
                    forward,
                });
            }
        }
        self.column = None;
        let went = self.search(t, true, count.unwrap_or(1));
        self.arrive(t, op.map(|o| o.0), went);
    }

    /// To what was last searched for, or against the way it was.
    fn search(&mut self, t: &Typed, same_way: bool, many: usize) -> Went {
        let Some(sought) = self.sought.as_ref().filter(|s| !s.text.is_empty()) else {
            self.said = Some(Said::Told("Nothing was searched for yet".to_owned()));
            return Went::Failed(t.at);
        };
        match sought.find(t, sought.forward == same_way, many) {
            Some(to) => Went::To(to, Reach::Before),
            None => {
                self.said = Some(Said::Told(format!("Not found: {}", sought.text)));
                Went::Failed(t.at)
            }
        }
    }

    // -- commands ------------------------------------------------------------------------------------

    fn command(&mut self, t: &mut Typed, key: Key) {
        let typed = key.typed();
        if let Some(prefix) = self.prefix.take() {
            return self.after_prefix(t, prefix, key);
        }
        self.named = false;
        if key == Key::ESCAPE {
            if !self.is_visual() && self.op.is_none() && self.count.is_none() {
                return;
            }
            self.column = self.column.filter(|_| !self.is_visual());
            (self.op, self.count) = (None, None);
            return self.leave_visual(t);
        }
        let takes_object = self.op.is_some() || self.is_visual();
        match typed {
            Some(c) if c.is_ascii_digit() && (c != '0' || self.count.is_some()) => {
                let digit = c.to_digit(10).map_or(0, |d| d as usize);
                let count = self.count.unwrap_or(0).saturating_mul(10).saturating_add(digit);
                self.count = Some(count.min(MOST));
                self.keys.pop();
                return;
            }
            Some('g' | 'f' | 'F' | 't' | 'T' | '\'' | '`' | '[' | ']' | 'z') => return self.prefix = Some(key),
            Some('r' | 'm' | 'q' | '@' | 'Z') if self.op.is_none() => return self.prefix = Some(key),
            Some('i' | 'a') if takes_object => return self.prefix = Some(key),
            Some(c @ (':' | '/' | '?')) => return self.ask_for_line(t, c),
            Some('"') => return self.swallow(t, |vim| vim.prefix = Some(plain('"'))),
            _ if key == ctrl('w') => return self.prefix = Some(key),
            _ => {}
        }
        if let Some((op, before)) = self.op.take() {
            let count = both(before, self.count.take());
            self.counted = count;
            if typed == Some(op.letter()) {
                self.whole_lines(t, op, count.unwrap_or(1));
            } else if matches!(typed, Some('v' | 'V')) || key == ctrl('v') {
                // It says how the motion that comes next is taken.
                self.op = Some((Op::Other('v'), count));
            } else if let Some(went) = self.motion(t, key, count, Some(op)) {
                self.arrive(t, Some(op), went);
            } else {
                self.refuse = true;
            }
            return;
        }
        let count = self.count.take();
        self.counted = count;
        if let Some(went) = self.motion(t, key, count, None) {
            return self.arrive(t, None, went);
        }
        if self.is_visual() {
            self.extent = self.chosen(t);
        }
        // An operator's motion may be to that column still, and so may visual mode's, or what comes after a key
        // that does nothing, as `J` does on the last line. With a count of 3 or more it goes to the line's start.
        let on_last = t.at.line + 1 == t.lines.len();
        if !matches!(typed, Some('.' | 'd' | 'c' | 'y' | '>' | '<' | 'v' | 'V' | 'Y' | 'S'))
            && !(typed == Some('J') && on_last && count.is_none_or(|n| n < 3) && !self.is_visual())
        {
            self.column = None;
        }
        if self.is_visual() {
            self.visual(t, key, count);
        } else {
            self.normal(t, key, count);
        }
    }

    /// Go where a motion went, or do what an operator does to all between.
    fn arrive(&mut self, t: &mut Typed, op: Option<Op>, went: Went) {
        match (went, op) {
            (Went::To(to, reach), Some(op)) => self.apply(t, op, t.at, to, reach),
            (Went::To(to, _) | Went::Failed(to), _) => t.at = to,
        }
    }

    /// `dd`, `cc`, `yy`.
    fn whole_lines(&mut self, t: &mut Typed, op: Op, many: usize) {
        let last = t.lines.len().saturating_sub(1);
        // As with `j`: fewer lines than asked for will do, but not none.
        if let Op::Other(_) = op {
            self.refuse = true;
            return;
        }
        if many > 1 && t.at.line >= last {
            return;
        }
        let to = At {
            line: (t.at.line + many - 1).min(last),
            ..t.at
        };
        self.apply(t, op, t.at, to, Reach::Lines);
    }

    /// What follows a key that takes another.
    fn after_prefix(&mut self, t: &mut Typed, prefix: Key, key: Key) {
        let (op, before) = self.op.take().map_or((None, None), |(op, n)| (Some(op), n));
        let count = both(before, self.count.take());
        self.counted = count;
        let many = count.unwrap_or(1);
        if key == Key::ESCAPE {
            return;
        }
        let typed = key.typed();
        match (prefix.typed(), typed) {
            (Some('r'), Some(c)) => {
                if self.is_visual() {
                    self.extent = self.chosen(t);
                    self.replace_chosen(t, c);
                } else {
                    self.replace_letters(t, &c.to_string().repeat(many), many);
                }
            }
            (Some('r'), None) if key == Key::ENTER && !self.is_visual() => self.replace_letters(t, "\n", many),
            (Some(how @ ('f' | 'F' | 't' | 'T')), Some(letter)) => {
                let letter = Letter {
                    letter,
                    forward: how.is_ascii_lowercase(),
                    till: how.eq_ignore_ascii_case(&'t'),
                };
                self.letter = Some(letter);
                let went = to_letter(t, letter, many, false);
                if matches!(went, Went::To(..)) {
                    self.column = None;
                }
                self.arrive(t, op, went);
            }
            (Some(how @ ('i' | 'a')), Some(c)) => self.object(t, op, c, how == 'a', many),
            (Some('g'), Some('g')) => {
                let went = Went::To(line_start(t, count.map_or(0, |n| n.saturating_sub(1))), Reach::Lines);
                self.column = None;
                self.arrive(t, op, went);
            }
            (Some('g'), Some(c @ ('j' | 'k'))) => {
                let went = self.by_shown_lines(t, c == 'j', many);
                self.arrive(t, op, went);
            }
            (Some('g'), Some(c)) if op == Some(Op::Other(c)) => self.refuse = true,
            // Operators that aren't here, which take a motion unless something is chosen.
            (Some('g'), Some(c @ ('q' | 'w' | 'u' | 'U' | '~' | '?' | '@' | 'c')))
            | (Some('z'), Some(c @ ('f' | 'F')))
                if op.is_none() =>
            {
                if self.is_visual() {
                    self.leave_visual(t);
                    self.refuse = true;
                } else {
                    self.op = Some((Op::Other(c), count));
                }
            }
            // These type over the text, or into it.
            (Some('g'), Some('i' | 'I' | 'R')) if op.is_none() => self.swallow(t, |vim| vim.mode = Mode::Insert),
            (Some('g'), Some('r' | '\'' | '`')) => self.prefix = Some(plain('@')),
            (Some('Z'), Some('Z')) => self.ask = Some(Ask::SaveAndClose),
            (Some('Z'), Some('Q')) => self.ask = Some(Ask::Discard),
            // A register's name goes before a command.
            (Some('"'), _) => self.named = true,
            _ => self.refuse = true,
        }
    }

    /// `r`: so many characters for something else, if there are so many.
    fn replace_letters(&mut self, t: &mut Typed, new: &str, many: usize) {
        let mut end = t.at;
        for _ in 0..many {
            let next = after(t, end);
            if next == end {
                return;
            }
            end = next;
        }
        (self.column, self.changes) = (None, true);
        t.remember(false);
        t.cut(t.at, end);
        t.insert_plain(new);
        t.at = before(t, t.at);
    }

    /// `gj` and `gk`: by lines as they're shown.
    fn by_shown_lines(&mut self, t: &Typed, down: bool, many: usize) -> Went {
        let mut at = t.at;
        let (mut piece, mut column) = t.shown_at(at);
        if let Some(kept) = self.column.filter(|c| *c == usize::MAX || t.is_whole(at.line)) {
            column = kept;
        }
        for _ in 0..many {
            let Some((line, next)) = t.shown_beside(at.line, piece, down) else {
                self.column = Some(column);
                let at = t.in_piece(at.line, piece, column);
                return Went::Failed(self.settled(t, at));
            };
            at = t.in_piece(line, next, column);
            piece = t.shown_at(at).0;
        }
        self.column = Some(column);
        let to_end = column == usize::MAX;
        Went::To(self.settled(t, at), if to_end { Reach::With } else { Reach::Before })
    }

    /// `iw`, `ap`, `i(`, and the rest.
    fn object(&mut self, t: &mut Typed, op: Option<Op>, which: char, around: bool, many: usize) {
        let mark = t.mark.filter(|_| self.is_visual());
        self.column = None;
        let found = match which {
            'w' | 'W' => {
                let mut walk = Walk {
                    t,
                    at: t.at,
                    big: which == 'W',
                };
                let found = walk.object(mark, many, around);
                let at = walk.at;
                match found {
                    Ok((start, reach)) => Some((start, at, reach)),
                    Err(start) => {
                        t.mark = mark.map(|_| start);
                        t.at = at;
                        return;
                    }
                }
            }
            'p' => objects::paragraph(t, mark, self.mode == Mode::VisualLine, many, around),
            '(' | ')' | 'b' => objects::block(t, mark, many, around, ('(', ')')),
            '{' | '}' | 'B' => objects::block(t, mark, many, around, ('{', '}')),
            '[' | ']' => objects::block(t, mark, many, around, ('[', ']')),
            '<' | '>' => objects::block(t, mark, many, around, ('<', '>')),
            '"' | '\'' | '`' => objects::quoted(t, many, around, which),
            _ => {
                self.refuse = true;
                return;
            }
        };
        let Some((start, end, reach)) = found else {
            return;
        };
        self.column = None;
        match op {
            Some(op) => self.apply(t, op, start, end, reach),
            // Nothing between two brackets is nothing to choose.
            None if start == end && reach == Reach::Before && !matches!(which, 'w' | 'W') => {}
            None => {
                (t.mark, t.at) = (Some(start), end);
                self.mode = if reach == Reach::Lines || (which == 'p' && self.mode == Mode::VisualLine) {
                    Mode::VisualLine
                } else {
                    Mode::Visual
                };
            }
        }
    }

    /// `r` in visual mode: every character chosen, and no line's end.
    fn replace_chosen(&mut self, t: &mut Typed, with: char) {
        let mark = t.mark.take().unwrap_or(t.at);
        let (mut first, mut last) = (mark.min(t.at), after(t, mark.max(t.at)));
        if self.mode == Mode::VisualLine {
            first.byte = 0;
            last.byte = line_of(t, last.line).len();
        }
        self.mode = Mode::Normal;
        self.column = None;
        self.changes = true;
        if t.between(first, last).trim_matches('\n').is_empty() {
            t.at = first;
            return;
        }
        t.remember(false);
        let gone = t.cut(first, last);
        let new: Vec<String> = gone
            .split('\n')
            .map(|l| with.to_string().repeat(l.graphemes(true).count()))
            .collect();
        t.insert_plain(&new.join("\n"));
        t.at = first;
    }

    /// Where a key moves the cursor, if it's a motion. A few go elsewhere for an operator.
    fn motion(&mut self, t: &Typed, key: Key, count: Option<usize>, op: Option<Op>) -> Option<Went> {
        let n = count.unwrap_or(1);
        let last = t.lines.len().saturating_sub(1);
        let Key(held, code) = key;
        let letter = match (held, code) {
            (Modifiers::NONE, Code::Left) => 'h',
            (Modifiers::NONE, Code::Right) => 'l',
            (Modifiers::NONE, Code::Down) => 'j',
            (Modifiers::NONE, Code::Up) => 'k',
            (Modifiers::NONE, Code::Backspace) => '\u{8}',
            (Modifiers::NONE, Code::Home) => '0',
            (Modifiers::NONE, Code::End) => '$',
            (Modifiers::NONE, Code::Enter) => '+',
            (Modifiers::CTRL, Code::Char('d' | 'u' | 'f' | 'b')) | (Modifiers::NONE, Code::PageUp | Code::PageDown) => {
                if op.is_some() {
                    return Some(Went::Failed(t.at));
                }
                let half = matches!(code, Code::Char('d' | 'u'));
                let by = if half { (t.page / 2).max(1) } else { t.page };
                let to = if matches!(code, Code::Char('d' | 'f') | Code::PageDown) {
                    (t.at.line + by).min(last)
                } else {
                    t.at.line.saturating_sub(by)
                };
                self.column = None;
                return Some(Went::To(line_start(t, to), Reach::Lines));
            }
            _ => key.typed()?,
        };
        let mut walk = Walk {
            t,
            at: t.at,
            big: letter.is_ascii_uppercase(),
        };
        let failed = Went::Failed(t.at);
        let mut column = None;
        let on_letter = line_of(t, t.at.line)
            .get(t.at.byte..)
            .is_some_and(|r| r.chars().next().is_some_and(|c| !is_blank(c)));
        // A key that does nothing doesn't change the column that `j` and `k` keep to.
        let mut stays = false;
        let went = match letter {
            // These two go over the ends of lines.
            ' ' => {
                let reach = walk.on_by(n, op.is_some(), self.is_visual());
                stays = walk.at == t.at;
                Went::To(walk.at, reach)
            }
            '\u{8}' => {
                let reach = walk.back_by(n, self.is_visual() || matches!(op, Some(Op::Delete | Op::Change)));
                stays = walk.at == t.at;
                Went::To(walk.at, reach)
            }
            'h' | 'l' => {
                let step = if letter == 'h' { before } else { after };
                for _ in 0..n {
                    let next = step(t, walk.at);
                    if next == walk.at {
                        break;
                    }
                    walk.at = next;
                }
                stays = t.at == self.settled(t, walk.at);
                Went::To(walk.at, Reach::Before)
            }
            'j' | 'k' => {
                let want = self
                    .column
                    .unwrap_or_else(|| width(slice_to(line_of(t, t.at.line), t.at.byte)));
                column = Some(want);
                let to = if letter == 'j' {
                    (t.at.line + n).min(last)
                } else {
                    t.at.line.saturating_sub(n)
                };
                if to == t.at.line {
                    failed
                } else {
                    let to = on_column(t, to, want);
                    Went::To(self.settled(t, to), Reach::Lines)
                }
            }
            '+' | '-' => {
                let to = if letter == '+' {
                    (t.at.line + n).min(last)
                } else {
                    t.at.line.saturating_sub(n)
                };
                stays = to == t.at.line;
                if stays {
                    failed
                } else {
                    Went::To(line_start(t, to), Reach::Lines)
                }
            }
            'n' | 'N' => self.search(t, letter == 'n', n),
            '*' | '#' => match word_here(t) {
                Some((start, text, whole)) => {
                    self.sought = Some(Sought {
                        text,
                        whole,
                        forward: letter == '*',
                    });
                    let from = Typed { at: start, ..t.bare() };
                    self.search(&from, true, n)
                }
                None => {
                    stays = true;
                    failed
                }
            },
            ';' | ',' => match self.letter {
                Some(l) => {
                    let forward = l.forward == (letter == ';');
                    let went = to_letter(t, Letter { forward, ..l }, n, true);
                    stays = matches!(went, Went::Failed(_));
                    went
                }
                None => {
                    stays = true;
                    failed
                }
            },
            '0' => Went::To(At { byte: 0, ..t.at }, Reach::Before),
            '^' => Went::To(line_start(t, t.at.line), Reach::Before),
            '$' => {
                column = Some(usize::MAX);
                if n > 1 && t.at.line == last {
                    failed
                } else {
                    let line = (t.at.line + n - 1).min(last);
                    let byte = line_of(t, line).len();
                    Went::To(At { line, byte }, Reach::With)
                }
            }
            // `cw` is `ce` on a word, but goes no further than the word it's at the end of.
            'w' | 'W' if op == Some(Op::Change) && on_letter => {
                walk.word_end(n, true, false);
                Went::To(walk.at, Reach::With)
            }
            'w' | 'W' => {
                walk.word_start(n, op.is_some());
                Went::To(walk.at, Reach::Before)
            }
            'e' | 'E' => {
                walk.word_end(n, false, false);
                Went::To(walk.at, Reach::With)
            }
            'b' | 'B' => {
                if walk.word_back(n, false) {
                    Went::To(walk.at, Reach::Before)
                } else {
                    Went::Failed(walk.at)
                }
            }
            'G' => Went::To(line_start(t, count.map_or(last, |n| n.saturating_sub(1))), Reach::Lines),
            '{' | '}' => paragraph(t, t.at, n, letter == '}').unwrap_or(failed),
            _ => return None,
        };
        if !stays {
            self.column = column;
        }
        Some(went)
    }

    /// Cut, copy, or change from one place to another, and leave the cursor at the first.
    fn apply(&mut self, t: &mut Typed, op: Op, from: At, to: At, mut reach: Reach) {
        self.column = None;
        let (start, mut end) = (from.min(to), from.max(to));
        let indent = |t: &Typed| start.byte <= first_letter(t, start.line).byte;
        if reach == Reach::With {
            end = after(t, end);
        } else if reach == Reach::Before && end.byte == 0 && end.line > start.line {
            // Up to the start of a line is to the end of the one before; and from an indent, that's whole lines.
            end.line -= 1;
            end.byte = line_of(t, end.line).len();
            if indent(t) {
                reach = Reach::Lines;
            }
        }
        // So is a cut of several lines that would leave nothing but blanks.
        let nothing_after = line_of(t, end.line)
            .get(end.byte..)
            .is_none_or(|rest| rest.chars().all(is_blank));
        if reach != Reach::Lines && op == Op::Delete && end.line > start.line && nothing_after && indent(t) {
            reach = Reach::Lines;
        }
        match op {
            Op::Other(_) => {
                self.refuse = true;
                return;
            }
            Op::In | Op::Out => return self.shift(t, op, (start.line, end.line), 1),
            Op::Delete | Op::Change => self.changes = true,
            Op::Yank => {}
        }
        if reach == Reach::Lines {
            self.apply_lines(t, op, start, end.line);
        } else {
            let takes = op == Op::Yank || (op == Op::Change && reach == Reach::With && !is_empty(t));
            self.apply_between(t, op, start, end, takes);
            // From the start of one line to the start of another, what's copied is whole lines.
            if reach == Reach::Exactly && start.byte == 0 && end.byte == 0 && t.copied.text.ends_with('\n') {
                t.copied.text.pop();
                t.copied.lines = true;
            }
        }
    }

    fn apply_lines(&mut self, t: &mut Typed, op: Op, start: At, last: usize) {
        if op != Op::Yank && is_empty(t) {
            return self.apply_between(t, op, At::default(), At::default(), false);
        }
        let first = start.line;
        let last = last.min(t.lines.len().saturating_sub(1));
        t.copied = Copied {
            text: t.lines.get(first..=last).unwrap_or_default().join("\n"),
            lines: true,
        };
        t.at = start;
        match op {
            Op::Delete => {
                t.remember(false);
                t.lines.drain(first..=last);
                if t.lines.is_empty() {
                    t.lines.push(String::new());
                }
                t.at = line_start(t, first);
            }
            Op::Change => {
                t.remember(false);
                t.lines.splice(first..=last, [String::new()]);
                t.at = At { line: first, byte: 0 };
                self.insert(t, true, 1);
            }
            _ => {}
        }
    }

    /// `takes`: even where there's nothing between, that's what is copied. What was copied before is kept
    /// otherwise.
    fn apply_between(&mut self, t: &mut Typed, op: Op, start: At, end: At, takes: bool) {
        t.at = start;
        if op == Op::Change || (op == Op::Delete && start != end) {
            t.remember(false);
        }
        if start != end || takes {
            let text = if op == Op::Yank {
                t.between(start, end)
            } else {
                t.cut(start, end)
            };
            t.copied = Copied { text, lines: false };
        }
        if op == Op::Change {
            self.insert(t, true, 1);
        }
    }

    /// `>` and `<`: each line in or out, but for the empty ones.
    fn shift(&mut self, t: &mut Typed, op: Op, (first, last): (usize, usize), times: usize) {
        (self.column, self.changes) = (None, true);
        t.remember(false);
        let by = isize::try_from(TAB.len() * times).unwrap_or(isize::MAX);
        let by = if op == Op::Out { -by } else { by };
        for line in t.lines.iter_mut().take(last + 1).skip(first).filter(|l| !l.is_empty()) {
            *line = indented(line, by);
        }
        t.at = line_start(t, first);
    }

    fn normal(&mut self, t: &mut Typed, key: Key, count: Option<usize>) {
        let n = count.unwrap_or(1);
        let line = t.at.line;
        if key == ctrl('r') {
            return (0..n).for_each(|_| t.travel(false));
        }
        // Those that are short for an operator and a motion.
        let short = match key.typed() {
            Some('x') => Some((Op::Delete, 'l')),
            None if key == Key::DELETE => Some((Op::Delete, 'l')),
            Some('X') => Some((Op::Delete, 'h')),
            Some('s') => Some((Op::Change, 'l')),
            Some('D') => Some((Op::Delete, '$')),
            Some('C') => Some((Op::Change, '$')),
            _ => None,
        };
        if let Some((op, motion)) = short {
            if let Some(went) = self.motion(t, plain(motion), count, Some(op)) {
                self.arrive(t, Some(op), went);
            }
            return;
        }
        let Some(c) = key.typed() else {
            if key == ctrl('o') || key == ctrl('i') || !matches!(key.1, Code::F(_)) {
                self.refuse = true;
            }
            return;
        };
        match c {
            'd' => self.op = Some((Op::Delete, count)),
            'c' => self.op = Some((Op::Change, count)),
            'y' => self.op = Some((Op::Yank, count)),
            '>' => self.op = Some((Op::In, count)),
            '<' => self.op = Some((Op::Out, count)),
            '=' | '!' => self.op = Some((Op::Other(c), count)),
            'S' => self.whole_lines(t, Op::Change, n),
            'Y' => self.whole_lines(t, Op::Yank, n),
            '.' => self.again(t, count),
            'i' | 'a' | 'I' | 'A' => {
                t.at = match c {
                    'a' => after(t, t.at),
                    'I' => first_letter(t, line),
                    'A' => At {
                        line,
                        byte: t.current().len(),
                    },
                    _ => t.at,
                };
                self.insert(t, false, n);
            }
            'o' | 'O' => {
                t.remember(false);
                let at = if c == 'o' { line + 1 } else { line };
                t.lines.insert(at.min(t.lines.len()), String::new());
                t.at = At { line: at, byte: 0 };
                self.insert(t, true, n);
            }
            'R' => self.swallow(t, |vim| vim.mode = Mode::Insert),
            'p' | 'P' => self.paste(t, c == 'p', n),
            'J' => {
                let there = t.lines.len() - line;
                self.changes = there > 1 || n > 2;
                self.counted = count.map(|n| n.min(there));
                join(t, n.max(2));
            }
            'u' => (0..n).for_each(|_| t.travel(true)),
            'v' | 'V' => {
                t.mark = Some(t.at);
                self.mode = if c == 'v' { Mode::Visual } else { Mode::VisualLine };
            }
            // Nothing else changes the text: a letter is never typed in by mistake.
            _ => self.refuse = true,
        }
    }

    /// How much is chosen, for `.` to choose as much again.
    fn chosen(&self, t: &Typed) -> Option<Extent> {
        let mark = t.mark?;
        let (start, end) = (mark.min(t.at), mark.max(t.at));
        let column = |at: At| width(slice_to(line_of(t, at.line), at.byte));
        let past = column(after(t, end)) + usize::from(after(t, end) == end);
        let lines = end.line - start.line;
        Some(Extent {
            mode: self.mode,
            lines,
            columns: match self.column {
                Some(usize::MAX) => usize::MAX,
                _ if lines == 0 => past - column(start),
                _ => past - 1,
            },
        })
    }

    fn choose(&mut self, t: &mut Typed, much: Extent) {
        t.mark = Some(t.at);
        self.mode = much.mode;
        let line = (t.at.line + much.lines).min(t.lines.len().saturating_sub(1));
        let column = if much.lines == 0 && much.columns != usize::MAX {
            width(slice_to(t.current(), t.at.byte)) + much.columns - 1
        } else {
            much.columns
        };
        t.at = on_column(t, line, column);
    }

    fn visual(&mut self, t: &mut Typed, key: Key, count: Option<usize>) {
        let typed = key.typed().or((key == Key::DELETE).then_some('x'));
        let mark = t.mark.unwrap_or(t.at);
        let (start, end) = (mark.min(t.at), mark.max(t.at));
        let op = match typed {
            Some('d' | 'x' | 'D' | 'X') => Op::Delete,
            Some('c' | 's' | 'C' | 'S' | 'R') => Op::Change,
            Some('y' | 'Y') => Op::Yank,
            Some(c @ ('>' | '<')) => {
                self.leave_visual(t);
                let op = if c == '>' { Op::In } else { Op::Out };
                return self.shift(t, op, (start.line, end.line), count.unwrap_or(1));
            }
            Some('J') => {
                let lines = self.mode == Mode::VisualLine;
                self.leave_visual(t);
                t.at = if lines { At { byte: 0, ..start } } else { start };
                self.changes = true;
                return join(t, (end.line - start.line + 1).max(2));
            }
            Some(c @ ('p' | 'P')) => return self.paste_over(t, c == 'P', count.unwrap_or(1)),
            Some('o') => {
                (t.mark, t.at) = (Some(t.at), mark);
                return;
            }
            Some(c @ ('v' | 'V')) => {
                let to = if c == 'v' { Mode::Visual } else { Mode::VisualLine };
                if self.mode == to {
                    self.leave_visual(t);
                } else {
                    self.mode = to;
                }
                return;
            }
            // These go on to type.
            Some('I' | 'A') => {
                return self.swallow(t, |vim| vim.mode = Mode::Insert);
            }
            _ => {
                self.refuse = true;
                if matches!(typed, Some('u' | 'U' | '~' | '=' | '!' | 'K')) {
                    self.leave_visual(t);
                }
                return;
            }
        };
        self.changes = op != Op::Yank;
        let lines = self.mode == Mode::VisualLine || typed.is_some_and(|c| c.is_ascii_uppercase());
        if let Some(extent) = self.extent.as_mut().filter(|_| lines) {
            extent.mode = Mode::VisualLine;
        }
        self.column = None;
        let byte = if t.at.line < mark.line { start.byte } else { 0 };
        let whole = At { byte, ..start };
        let past = self.past_chosen(t, end);
        self.leave_visual(t);
        if lines {
            self.apply_lines(t, op, whole, end.line);
        } else {
            self.apply_between(t, op, start, past, op == Op::Yank);
        }
    }

    /// The end of what's chosen, with the last of it: on the end of a line, the end of the line too.
    fn past_chosen(&self, t: &Typed, end: At) -> At {
        let past = after(t, end);
        if past == end && end.line + 1 < t.lines.len() {
            At {
                line: end.line + 1,
                byte: 0,
            }
        } else {
            past
        }
    }

    /// `p` in visual mode: what was copied in place of what's chosen, which is copied in turn, unless it's `P`.
    fn paste_over(&mut self, t: &mut Typed, keeps: bool, n: usize) {
        let mark = t.mark.unwrap_or(t.at);
        let (start, end) = (mark.min(t.at), mark.max(t.at));
        let whole = self.mode == Mode::VisualLine;
        let new = t.copied.clone();
        let was_empty = is_empty(t);
        let keeps_copied = keeps || was_empty;
        self.leave_visual(t);
        (self.column, self.changes) = (None, true);
        t.remember(false);
        let gone = if whole {
            let gone: Vec<String> = t.lines.drain(start.line..=end.line).collect();
            Copied {
                text: gone.join("\n"),
                lines: true,
            }
        } else {
            let past = self.past_chosen(t, end);
            Copied {
                text: t.cut(start, past),
                lines: false,
            }
        };
        if whole || new.lines {
            let mut at = start.line;
            if !whole {
                // What's left of the line goes on after the lines put in.
                let rest = line_of(t, at).get(start.byte..).unwrap_or_default().to_owned();
                if let Some(line) = t.lines.get_mut(at) {
                    line.truncate(start.byte);
                }
                at += 1;
                t.lines.insert(at, rest);
            }
            let new: Vec<String> = std::iter::repeat_n(new.text.split('\n').map(str::to_owned), n)
                .flatten()
                .collect();
            t.lines.splice(at..at, new);
            if was_empty && !whole {
                t.lines.pop();
            }
            t.at = line_start(t, at);
        } else {
            t.at = start;
            t.insert_plain(&new.text.repeat(n));
            t.at = if new.text.is_empty() || new.text.contains('\n') {
                start
            } else {
                before(t, t.at)
            };
        }
        if !keeps_copied && (gone.lines || !gone.text.is_empty()) {
            t.copied = gone;
        }
        // As vim has it, `.` after this only cuts.
        self.keys = vec![plain('d')];
        self.quiet = keeps;
    }

    fn paste(&mut self, t: &mut Typed, after_it: bool, n: usize) {
        self.changes = true;
        let Copied { text, lines } = t.copied.clone();
        if text.is_empty() && !lines {
            return;
        }
        t.remember(false);
        if lines {
            let new: Vec<String> = std::iter::repeat_n(text.split('\n').map(str::to_owned), n)
                .flatten()
                .collect();
            let at = if after_it { t.at.line + 1 } else { t.at.line };
            let at = at.min(t.lines.len());
            t.lines.splice(at..at, new);
            t.at = line_start(t, at);
        } else {
            if after_it {
                t.at = after(t, t.at);
            }
            let start = t.at;
            t.insert_plain(&text.repeat(n));
            // On the last character of a piece of a line, or the first of several lines.
            t.at = if text.contains('\n') { start } else { before(t, t.at) };
        }
    }
}

fn put(t: &mut Typed, did: &Did) {
    match did {
        Did::Typed(text) => t.insert(text),
        Did::Completed(bytes, text) => t.complete(*bytes, text),
        Did::Took(Key::DELETE) => t.remove(t.right()),
        // From the start of a line, all of them join it to the one before.
        Did::Took(key) => {
            let to = if t.at.byte == 0 || *key == Key::BACKSPACE {
                t.left()
            } else if *key == ctrl('u') {
                At { byte: 0, ..t.at }
            } else {
                word_before(t)
            };
            t.remove(to);
        }
    }
}

/// Where ctrl+w takes back to: the blanks before the cursor, and the word before them.
fn word_before(t: &Typed) -> At {
    let line = slice_to(t.current(), t.at.byte);
    let kept = line.trim_end_matches(is_blank);
    let class = kept.chars().next_back().map(Class::of);
    let byte = kept
        .trim_end_matches(|c| Some(Class::of(c)) == class && !is_blank(c))
        .len();
    At { byte, ..t.at }
}

/// The count before an operator, times the one after it: `2d3w` is `d6w`. None if neither was typed, since
/// `dG` isn't `d1G`.
fn both(one: Option<usize>, other: Option<usize>) -> Option<usize> {
    if one.is_none() && other.is_none() {
        return None;
    }
    Some(one.unwrap_or(1).saturating_mul(other.unwrap_or(1)).min(MOST))
}

/// Where `f` and `t` go, and `;` and `,` after them.
fn to_letter(t: &Typed, letter: Letter, many: usize, again: bool) -> Went {
    let reach = if letter.forward { Reach::With } else { Reach::Before };
    letter
        .find(t, many, again)
        .map_or(Went::Failed(t.at), |to| Went::To(to, reach))
}

/// Text with its indent moved, by so many blanks.
fn indented(line: &str, by: isize) -> String {
    let text = line.trim_start_matches(is_blank);
    let wide = line.chars().take_while(|c| is_blank(*c)).fold(0_usize, |n, c| {
        if c == '\t' {
            (n / TAB.len() + 1) * TAB.len()
        } else {
            n + 1
        }
    });
    " ".repeat(wide.saturating_add_signed(by)) + text
}

/// What an indent is made of.
fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t')
}

/// `J`: so many lines as one, with a space between where there's none, and no indents.
fn join(t: &mut Typed, many: usize) {
    let line = t.at.line;
    let there = t.lines.len() - line;
    if there < 2 {
        if many > 2 {
            t.at.byte = 0; // as vim has it
        }
        return;
    }
    t.remember(false);
    let blank = |l: &str| l.ends_with([' ', '\t']);
    let mut spaced = blank(t.current());
    for _ in 1..many.min(there) {
        let next = t.lines.remove(line + 1);
        let next = next.trim_start_matches(is_blank);
        let Some(here) = t.lines.get_mut(line) else {
            return;
        };
        t.at = At { line, byte: here.len() };
        if !(here.is_empty() || spaced || next.is_empty() || next.starts_with(')')) {
            here.push(' ');
        }
        spaced = blank(next);
        here.push_str(next);
    }
}

fn is_empty(t: &Typed) -> bool {
    t.lines.len() < 2 && t.current().is_empty()
}

fn line_of(t: &Typed, line: usize) -> &str {
    t.lines.get(line).map(String::as_str).unwrap_or_default()
}

/// Where the cursor rests out of insert mode: on a character, never past the last.
pub(super) fn rest(t: &Typed, at: At) -> At {
    let at = t.near(at);
    if at.byte >= line_of(t, at.line).len() {
        before(t, at)
    } else {
        at
    }
}

/// The character before, on the same line.
fn before(t: &Typed, at: At) -> At {
    let back = slice_to(line_of(t, at.line), at.byte).graphemes(true).next_back();
    At {
        byte: at.byte - back.map_or(0, str::len),
        ..at
    }
}

/// The place after the character there, on the same line.
pub(super) fn after(t: &Typed, at: At) -> At {
    let next = line_of(t, at.line)
        .get(at.byte..)
        .and_then(|r| r.graphemes(true).next());
    At {
        byte: at.byte + next.map_or(0, str::len),
        ..at
    }
}

/// Past a line's indent: its end, if it's all blank.
fn first_letter(t: &Typed, line: usize) -> At {
    let text = line_of(t, line);
    At {
        line,
        byte: text.len() - text.trim_start_matches(is_blank).len(),
    }
}

/// The first letter of a line, or of the last if there aren't so many.
fn line_start(t: &Typed, line: usize) -> At {
    rest(t, first_letter(t, line.min(t.lines.len().saturating_sub(1))))
}

/// The place in a line nearest a column: its end, if it's shorter.
fn on_column(t: &Typed, line: usize, column: usize) -> At {
    let mut byte = 0;
    let mut used = 0;
    for g in line_of(t, line).graphemes(true) {
        used += width(g);
        if used > column {
            break;
        }
        byte += g.len();
    }
    At { line, byte }
}

/// The empty line so many paragraphs on, or the start or end of the text if there's one fewer. None if there
/// are fewer still.
fn paragraph(t: &Typed, at: At, many: usize, down: bool) -> Option<Went> {
    let last = t.lines.len().saturating_sub(1);
    let mut line = at.line;
    for left in (0..many).rev() {
        let mut text = !line_of(t, line).is_empty();
        loop {
            if line == if down { last } else { 0 } {
                if left > 0 {
                    return None;
                }
                break;
            }
            line = if down { line + 1 } else { line - 1 };
            let empty = line_of(t, line).is_empty();
            text |= !empty;
            if text && empty {
                break;
            }
        }
    }
    let end = line_of(t, line).len();
    Some(if down && line == last && end > 0 {
        Went::To(rest(t, At { line, byte: end }), Reach::With)
    } else {
        Went::To(At { line, byte: 0 }, Reach::Before)
    })
}

#[cfg(test)]
mod against_vim;
#[cfg(test)]
mod tests;
