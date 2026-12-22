//! What's typed after `:`. A line to go to, saving and closing, and putting one text in place of another; and
//! nothing more of vim's.

use super::{Ask, At, Said, Sought, Typed, Vim, line_start};

/// What a command comes to.
#[derive(Debug, PartialEq, Eq)]
enum Command<'c> {
    Go(usize),
    Ask(Ask),
    /// In these lines, one text in place of another: every one, or the first in each line.
    Replace {
        lines: (usize, usize),
        old: String,
        new: String,
        all: bool,
    },
    Unknown(&'c str),
}

/// The lines that a command is for, counted from 0.
struct Lines {
    here: usize,
    last: usize,
    chosen: Option<(usize, usize)>,
}

impl Lines {
    /// A line, as `12`, `.`, `$`, `'<`, or `'>`, and so many more or fewer; and what's after it.
    fn one<'c>(&self, text: &'c str) -> Option<(usize, &'c str)> {
        let number = |text: &'c str| {
            let end = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
            let (digits, rest) = text.split_at_checked(end)?;
            // One too big for a number is only past the last.
            (end > 0).then(|| (digits.parse().unwrap_or(usize::MAX), rest))
        };
        let (mut line, mut rest) = if let Some((n, rest)) = number(text) {
            (n.saturating_sub(1), rest)
        } else if let Some(rest) = text.strip_prefix('.') {
            (self.here, rest)
        } else if let Some(rest) = text.strip_prefix('$') {
            (self.last, rest)
        } else if let Some(rest) = text.strip_prefix("'<") {
            (self.chosen?.0, rest)
        } else if let Some(rest) = text.strip_prefix("'>") {
            (self.chosen?.1, rest)
        } else if text.starts_with(['+', '-']) {
            (self.here, text)
        } else {
            return None;
        };
        while let Some(more) = rest.strip_prefix(['+', '-']) {
            let (by, after) = number(more).unwrap_or((1, more));
            line = if rest.starts_with('+') {
                line.saturating_add(by)
            } else {
                line.saturating_sub(by)
            };
            rest = after;
        }
        Some((line, rest))
    }

    /// One line, or two with a comma between, or `%` for all.
    fn range<'c>(&self, text: &'c str) -> (Option<(usize, usize)>, &'c str) {
        if let Some(rest) = text.strip_prefix('%') {
            return (Some((0, self.last)), rest);
        }
        let Some((first, rest)) = self.one(text) else {
            return (None, text);
        };
        match rest.strip_prefix(',').and_then(|r| self.one(r)) {
            Some((last, rest)) => (Some((first.min(last), first.max(last))), rest),
            None => (Some((first, first)), rest),
        }
    }

    fn command<'c>(&self, text: &'c str) -> Command<'c> {
        let (range, rest) = self.range(text.trim());
        let name = rest.trim_start();
        let ask = match name {
            "w" | "write" | "w!" => Some(Ask::Save),
            "q" | "quit" => Some(Ask::Close),
            "q!" | "quit!" => Some(Ask::Discard),
            "wq" | "wq!" | "x" | "xit" | "exit" | "x!" => Some(Ask::SaveAndClose),
            _ => None,
        };
        match (range, ask) {
            (Some((_, last)), _) if name.is_empty() => Command::Go(last),
            (None, Some(ask)) => Command::Ask(ask),
            _ => self
                .replacing(range, name)
                .unwrap_or_else(|| Command::Unknown(text.trim())),
        }
    }

    /// `s/old/new/g`, with any mark for the `/`.
    fn replacing(&self, range: Option<(usize, usize)>, text: &str) -> Option<Command<'static>> {
        let rest = text.strip_prefix("substitute").or_else(|| text.strip_prefix('s'))?;
        let mark = rest
            .chars()
            .next()
            .filter(|c| c.is_ascii_punctuation() && !matches!(c, '\\' | '"' | '|' | '&'))?;
        let mut parts = vec![String::new()];
        let mut letters = rest.get(1..)?.chars().peekable();
        while let Some(c) = letters.next() {
            if c == mark && parts.len() < 3 {
                parts.push(String::new());
                continue;
            }
            let to = parts.last_mut()?;
            if c == '\\' && letters.peek() == Some(&mark) {
                to.extend(letters.next());
            } else {
                to.push(c);
            }
        }
        let mut parts = parts.into_iter();
        let (old, new) = (parts.next()?, parts.next().unwrap_or_default());
        let all = match parts.next().as_deref().map(str::trim) {
            None | Some("") => false,
            Some("g") => true,
            Some(_) => return None,
        };
        Some(Command::Replace {
            lines: range.unwrap_or((self.here, self.here)),
            old,
            new,
            all,
        })
    }
}

impl Vim {
    pub(super) fn run_line(&mut self, t: &mut Typed, text: &str) {
        let lines = Lines {
            here: t.at.line,
            last: t.lines.len().saturating_sub(1),
            chosen: self.chosen_lines,
        };
        match lines.command(text) {
            _ if text.trim().is_empty() => {}
            Command::Go(line) => {
                self.column = None;
                t.at = line_start(t, line);
            }
            Command::Ask(ask) => self.ask = Some(ask),
            Command::Replace { lines, old, new, all } => self.replace(t, lines, old, &new, all),
            Command::Unknown(text) => self.said = Some(Said::Refused(format!(":{text}"))),
        }
    }

    fn replace(&mut self, t: &mut Typed, (first, last): (usize, usize), old: String, new: &str, all: bool) {
        if last >= t.lines.len() {
            self.said = Some(Said::Told("There aren't so many lines".to_owned()));
            return;
        }
        let before = self.sought.take();
        let old = if old.is_empty() {
            before.as_ref().map(|s| s.text.clone()).unwrap_or_default()
        } else {
            old
        };
        if old.is_empty() {
            self.said = Some(Said::Told("Nothing was searched for yet".to_owned()));
            return;
        }
        let mut many = 0;
        let mut changed = Vec::new();
        for (n, line) in t.lines.iter().enumerate().take(last + 1).skip(first) {
            let here = line.matches(&old).count().min(if all { usize::MAX } else { 1 });
            if here > 0 {
                many += here;
                changed.push((n, line.replacen(&old, new, here)));
            }
        }
        if let Some(line) = changed.last().map(|c| c.0) {
            self.column = None;
            t.remember(false);
            for (n, text) in changed {
                if let Some(line) = t.lines.get_mut(n) {
                    *line = text;
                }
            }
            t.at = line_start(t, line);
            self.said = Some(Said::Told(format!("{many} replaced")));
        } else {
            self.said = Some(Said::Told(format!("Not found: {old}")));
        }
        self.sought = Some(Sought {
            text: old,
            whole: false,
            forward: before.is_none_or(|s| s.forward),
        });
    }

    /// The first and last line chosen, for a command that's typed next.
    pub(super) fn choose_lines(&mut self, one: At, other: At) {
        self.chosen_lines = Some((one.line.min(other.line), one.line.max(other.line)));
    }
}
