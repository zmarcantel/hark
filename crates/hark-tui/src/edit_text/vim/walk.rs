//! Going through text by characters and words, and what `iw` and `aw` take in.

use super::{At, Reach, Typed, after, before, line_of, rest};

/// What a character is, for words: `w` stops where one kind gives way to another. Scripts that don't put blanks
/// between words are kinds of their own, as in vim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Blank,
    Punctuation,
    Word,
    Emoji,
    /// A script, by where it starts.
    Script(u32),
}

impl Class {
    pub fn of(c: char) -> Class {
        match u32::from(c) {
            0x3000 => Class::Blank,
            _ if c.is_whitespace() => Class::Blank,
            _ if c.is_alphanumeric() && c < '\u{2000}' || c == '_' => Class::Word,
            0..0x100 => Class::Punctuation,
            0x1f000..0x20000 => Class::Emoji,
            0x2070..0x2080 => Class::Script(0x2070),
            0x2080..0x2095 => Class::Script(0x2080),
            0x2000..0x2800 | 0x2900..0x2999 | 0x3001..0x3021 | 0x3030 | 0x303d => Class::Punctuation,
            0xfd3e..0xfd40 | 0xfe30..0xfe6c | 0xff00..0xff10 | 0xff1a..0xff21 => Class::Punctuation,
            0xff3b..0xff41 | 0xff5b..0xff66 => Class::Punctuation,
            0x3040..0x30a0 => Class::Script(0x3040),
            0x30a0..0x3100 => Class::Script(0x30a0),
            0x3300..0xa000 | 0xf900..0xfb00 | 0x20000..0x32000 => Class::Script(0x4e00),
            0xac00..0xd7a4 => Class::Script(0xac00),
            _ => Class::Word,
        }
    }
}

/// A place that goes from character to character, and over the ends of lines, which count as blanks. What it
/// does is what vim's own does, step by step: the exceptions are vim's.
pub struct Walk<'t> {
    pub t: &'t Typed,
    pub at: At,
    /// Words are all that's between blanks.
    pub big: bool,
}

/// What a step came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Another character of the line.
    On,
    /// The end of a line, or over one.
    Over,
    /// Nowhere: it's at the start or the end of the text.
    Stuck,
}

impl Walk<'_> {
    pub fn class(&self) -> Class {
        let letter = line_of(self.t, self.at.line)
            .get(self.at.byte..)
            .and_then(|r| r.chars().next());
        match letter {
            None => Class::Blank,
            Some(c) => match Class::of(c) {
                Class::Blank => Class::Blank,
                _ if self.big => Class::Word,
                class => class,
            },
        }
    }

    pub fn on_empty_line(&self) -> bool {
        line_of(self.t, self.at.line).is_empty()
    }

    fn next(&mut self) -> Step {
        let next = after(self.t, self.at);
        if next != self.at {
            self.at = next;
            if next.byte == line_of(self.t, next.line).len() {
                Step::Over
            } else {
                Step::On
            }
        } else if self.at.line + 1 < self.t.lines.len() {
            self.at = At {
                line: self.at.line + 1,
                byte: 0,
            };
            Step::Over
        } else {
            Step::Stuck
        }
    }

    /// Space, so many times. For an operator, the end of a line counts as one of its characters.
    pub fn on_by(&mut self, many: usize, for_op: bool, past_end: bool) -> Reach {
        let mut reach = Reach::Before;
        for _ in 0..many {
            let next = after(self.t, self.at);
            let len = line_of(self.t, self.at.line).len();
            let is_last = self.at.line + 1 >= self.t.lines.len();
            if next.byte < len || (past_end && next != self.at) {
                self.at = next;
            } else if len > 0 && for_op && (is_last || reach == Reach::Before) {
                reach = Reach::With;
            } else if !is_last {
                self.at = At {
                    line: self.at.line + 1,
                    byte: 0,
                };
                reach = Reach::Before;
            }
        }
        reach
    }

    /// Backspace, so many times. `past_end`: from the start of a line to past the last character of the one before.
    pub fn back_by(&mut self, many: usize, past_end: bool) -> Reach {
        let mut reach = Reach::Before;
        for _ in 0..many {
            if self.back() == Step::Over {
                if !past_end {
                    self.at = rest(self.t, self.at);
                } else if self.at.byte > 0 {
                    reach = Reach::Exactly;
                }
            }
        }
        reach
    }

    pub fn back(&mut self) -> Step {
        if self.at.byte > 0 {
            self.at = before(self.t, self.at);
            Step::On
        } else if self.at.line > 0 {
            let line = self.at.line - 1;
            self.at = At {
                line,
                byte: line_of(self.t, line).len(),
            };
            Step::Over
        } else {
            Step::Stuck
        }
    }

    /// Past all of one class. False if the text ends first.
    fn skip(&mut self, class: Class, step: fn(&mut Self) -> Step) -> bool {
        while self.class() == class {
            if step(self) == Step::Stuck {
                return false;
            }
        }
        true
    }

    /// `w`. For an operator, the last word goes no further than the end of its line.
    pub fn word_start(&mut self, many: usize, in_line: bool) -> bool {
        for left in (0..many).rev() {
            let class = self.class();
            let on_last = self.at.line + 1 >= self.t.lines.len();
            let stop = in_line && left == 0;
            match self.next() {
                Step::Stuck => return false,
                Step::Over if on_last => return false,
                Step::Over if stop => return true,
                _ => {}
            }
            if class != Class::Blank {
                while self.class() == class {
                    let step = self.next();
                    if step == Step::Stuck || (step == Step::Over && stop) {
                        return true;
                    }
                }
            }
            while self.class() == Class::Blank && !self.on_empty_line() {
                let step = self.next();
                if step == Step::Stuck || (step == Step::Over && (on_last || stop)) {
                    return true;
                }
            }
        }
        true
    }

    /// `b`. `stop`: the start of the word it's at the start of already will do.
    pub fn word_back(&mut self, many: usize, mut stop: bool) -> bool {
        for _ in 0..many {
            let class = self.class();
            if self.back() == Step::Stuck {
                return false;
            }
            if !stop || class == self.class() || class == Class::Blank {
                loop {
                    if self.class() != Class::Blank {
                        if !self.skip(self.class(), Self::back) {
                            return true;
                        }
                        self.next();
                        break;
                    }
                    if self.on_empty_line() {
                        break;
                    }
                    if self.back() == Step::Stuck {
                        return true;
                    }
                }
            } else {
                self.next();
            }
            stop = false;
        }
        true
    }

    /// `e`. `stop`: the end of the word it's at the end of already will do. `empty`: so will an empty line.
    pub fn word_end(&mut self, many: usize, mut stop: bool, empty: bool) -> bool {
        for _ in 0..many {
            let class = self.class();
            if self.next() == Step::Stuck {
                return false;
            }
            let mut found = false;
            if class != Class::Blank && self.class() == class {
                if !self.skip(class, Self::next) {
                    return false;
                }
            } else if !stop || class == Class::Blank {
                while self.class() == Class::Blank && !found {
                    if empty && self.on_empty_line() {
                        found = true;
                    } else if self.next() == Step::Stuck {
                        return false;
                    }
                }
                if !found && !self.skip(self.class(), Self::next) {
                    return false;
                }
            }
            if !found {
                self.back();
            }
            stop = false;
        }
        true
    }

    /// The end of the word before, on the same line: its start, if there's none.
    fn word_end_back(&mut self) -> bool {
        let class = self.class();
        match self.back() {
            Step::Stuck => return false,
            Step::Over => return true,
            Step::On => {}
        }
        if class != Class::Blank {
            while self.class() == class {
                if self.back() != Step::On {
                    return true;
                }
            }
        }
        while self.class() == Class::Blank && !self.on_empty_line() {
            if self.back() != Step::On {
                return true;
            }
        }
        true
    }

    /// To the first of what it's on, in its line.
    fn first_of_class(&mut self) {
        let class = self.class();
        while self.at.byte > 0 {
            let here = self.at;
            self.back();
            if self.class() != class {
                self.at = here;
                break;
            }
        }
    }

    /// To the next character, or the one before, where an end of a line isn't one.
    fn over_end(&mut self, step: fn(&mut Self) -> Step) -> Step {
        match step(self) {
            Step::Over if self.at.byte > 0 => step(self),
            other => other,
        }
    }

    /// `iw` and `aw`, or so many: where they start, leaving this on the last character. With more than one
    /// character chosen already, that much more. If there aren't so many, where what was found starts.
    pub fn object(&mut self, mark: Option<At>, many: usize, around: bool) -> Result<(At, Reach), At> {
        let mut left = many;
        let mut start = mark.unwrap_or(self.at);
        let mut reach = Reach::With;
        let mut wants_blanks = false;
        if start == self.at {
            self.first_of_class();
            let first = self.at;
            if (self.class() == Class::Blank) == around {
                if !self.word_end(1, true, true) {
                    return Err(start);
                }
            } else {
                self.word_start(1, true);
                if self.at.byte == 0 {
                    self.over_end(Self::back);
                } else {
                    self.at = before(self.t, self.at);
                }
                wants_blanks = around;
            }
            start = first;
            left -= 1;
        }
        while left > 0 {
            reach = Reach::With;
            if mark.is_some() && self.at < start {
                if self.over_end(Self::back) == Step::Stuck {
                    return Err(start);
                }
                if around == (self.class() == Class::Blank) {
                    if !self.word_back(1, true) {
                        return Err(start);
                    }
                } else {
                    if !self.word_end_back() {
                        return Err(start);
                    }
                    self.over_end(Self::next);
                }
            } else {
                if self.over_end(Self::next) == Step::Stuck {
                    return Err(start);
                }
                if around != (self.class() == Class::Blank) {
                    if !self.word_start(1, true) && left > 1 {
                        return Err(start);
                    }
                    if self.at.byte == 0 {
                        reach = Reach::Before;
                    } else {
                        self.at = before(self.t, self.at);
                    }
                } else if !self.word_end(1, true, true) {
                    return Err(start);
                }
            }
            left -= 1;
        }
        // With no blanks after it, `aw` takes those before, but never an indent.
        if wants_blanks && (self.class() != Class::Blank || (self.at.byte == 0 && reach == Reach::Before)) {
            let end = std::mem::replace(&mut self.at, start);
            if self.at.byte > 0 {
                self.back();
                self.first_of_class();
                if self.class() == Class::Blank && self.at.byte > 0 {
                    start = self.at;
                }
            }
            self.at = end;
        }
        Ok((start, reach))
    }
}
