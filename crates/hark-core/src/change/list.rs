//! A list in the front matter, as it's written: which lines are each entry's, so that one can be changed and the
//! others left as they are.

use crate::{
    change::edit::{comment_of, comments_in, field_of, is_comment},
    format::wait::{self, Wait, WaitKind},
    format::yaml::{self, Value, render_str},
    text,
};

/// What `requires` is to be written as, from its lines: an entry on each, and nothing in brackets or braces. None if
/// it's so already, or can't be put so.
pub(crate) fn in_shape(lines: &[String]) -> Option<Vec<String>> {
    // Nearly every one is settled here, without being read again.
    let (head, rest) = lines.split_first()?;
    if !std::iter::once(head).chain(rest).any(|l| l.contains(['[', '{'])) {
        return None;
    }
    let mut list = List::read(field_of(head)?, lines)?;
    list.spread();
    list.write().filter(|new| new != lines && !new.is_empty())
}

/// One entry, from its dash on.
#[derive(Debug, Clone)]
struct Listed {
    /// The comments above it.
    above: Vec<String>,
    lines: Vec<String>,
    value: Value,
}

/// A field that holds a list, with an entry on each line.
#[derive(Debug, Clone)]
pub(crate) struct List {
    head: String,
    /// What comes before each dash.
    indent: String,
    entries: Vec<Listed>,
    below: Vec<String>,
}

fn indent_of(line: &str) -> &str {
    text::slice_to(line, line.len() - line.trim_start().len())
}

fn starts_entry(line: &str) -> bool {
    line.trim_start()
        .strip_prefix('-')
        .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t']))
}

fn says_nothing(line: &str) -> bool {
    line.trim().is_empty() || is_comment(line)
}

impl List {
    /// The list in a field's lines; None if that isn't what they hold. None at all is an empty one.
    pub fn read(field: &str, lines: &[String]) -> Option<List> {
        let empty = List {
            head: format!("{field}:"),
            indent: "  ".to_owned(),
            entries: Vec::new(),
            below: Vec::new(),
        };
        let Some((head, rest)) = lines.split_first() else {
            return Some(empty);
        };
        let opens = text::slice_to(head, head.len() - comment_of(head).len())
            .trim_end()
            .ends_with(':');
        match rest.iter().find(|l| !says_nothing(l)) {
            Some(first) if opens && starts_entry(first) => List::in_lines(head, rest, indent_of(first)),
            _ => List::in_brackets(empty, lines),
        }
    }

    fn in_lines(head: &str, rest: &[String], indent: &str) -> Option<List> {
        let mut entries: Vec<(Vec<String>, Vec<String>)> = Vec::new();
        let mut noted: Vec<String> = Vec::new();
        // A comment that's as deep as the rest of an entry is the entry's.
        let settle = |entries: &mut Vec<(Vec<String>, Vec<String>)>, noted: &mut Vec<String>| {
            if let Some((_, lines)) = entries.last_mut().filter(|(_, lines)| lines.len() > 1) {
                let deep = |l: &&String| is_comment(l) && indent_of(l).len() > indent.len();
                let theirs = noted.iter().take_while(deep).count();
                lines.extend(noted.drain(..theirs));
            }
        };
        for line in rest {
            if says_nothing(line) {
                noted.push(line.clone());
            } else if indent_of(line) == indent && starts_entry(line) {
                settle(&mut entries, &mut noted);
                entries.push((std::mem::take(&mut noted), vec![line.clone()]));
            } else {
                let (_, lines) = entries.last_mut()?;
                lines.append(&mut noted);
                lines.push(line.clone());
            }
        }
        settle(&mut entries, &mut noted);
        let read = |(above, lines): (Vec<String>, Vec<String>)| match yaml::load(&lines.join("\n")).ok()? {
            Value::List(mut one) if one.len() == 1 => Some(Listed {
                above,
                lines,
                value: one.pop()?,
            }),
            _ => None,
        };
        Some(List {
            head: head.to_owned(),
            indent: indent.to_owned(),
            entries: entries.into_iter().map(read).collect::<Option<_>>()?,
            below: noted,
        })
    }

    /// One that's written `[a, b]`, on one line or several, given a line for each entry.
    fn in_brackets(empty: List, lines: &[String]) -> Option<List> {
        let whole = lines.join("\n");
        let found = yaml::entries(&whole)?;
        let mut out = empty;
        out.head = format!("{}:", field_of(lines.first()?)?);
        let comments = |gap: &str| -> Vec<(bool, String)> {
            let of = |l: &str| {
                if is_comment(l) {
                    l.trim().to_owned()
                } else {
                    comment_of(l).trim().to_owned()
                }
            };
            let each = gap.split('\n').enumerate().map(|(n, l)| (n == 0, of(l)));
            each.filter(|(_, c)| !c.is_empty()).collect()
        };
        let line = |c: String| format!("  {c}");
        let mut at = 0;
        let mut above: Vec<String> = Vec::new();
        for (value, range) in found {
            for (beside, comment) in comments(text::slice(&whole, at, range.start)) {
                match out
                    .entries
                    .last_mut()
                    .and_then(|e| e.lines.last_mut())
                    .filter(|_| beside)
                {
                    Some(last) => last.push_str(&format!("  {comment}")),
                    None => above.push(line(comment)),
                }
            }
            let mut written = text::slice(&whole, range.start, range.end).split('\n');
            let first = format!("  - {}", written.next().unwrap_or_default());
            out.entries.push(Listed {
                above: std::mem::take(&mut above),
                lines: std::iter::once(first)
                    .chain(written.map(|l| format!("    {l}")))
                    .collect(),
                value,
            });
            at = range.end;
        }
        // What's after the bracket is about the list.
        let rest = text::slice_from(&whole, at);
        let (inside, after) = rest.rsplit_once(']').unwrap_or((rest, ""));
        for (beside, comment) in comments(inside) {
            match out
                .entries
                .last_mut()
                .and_then(|e| e.lines.last_mut())
                .filter(|_| beside)
            {
                Some(last) => last.push_str(&format!("  {comment}")),
                None => out.below.push(line(comment)),
            }
        }
        for (n, (_, comment)) in comments(after).into_iter().enumerate() {
            if n == 0 {
                out.head.push_str(&format!("  {comment}"));
            } else {
                out.below.push(line(comment));
            }
        }
        Some(out)
    }

    /// Give what's in braces lines of its own. An entry that can't be read stays as it was typed, for whoever puts it
    /// right.
    pub fn spread(&mut self) {
        for entry in self.entries.iter_mut().filter(|e| e.value.as_str().is_none()) {
            if matches!(Wait::read(&entry.value).0, Wait::Unread(_)) {
                continue;
            }
            let Some(mut new) = yaml::spread(&entry.lines.join("\n"), &self.indent) else {
                continue;
            };
            let mut comments = comments_in(&entry.lines).into_iter();
            match (entry.lines.as_slice(), new.first_mut()) {
                ([_], Some(first)) => comments.for_each(|c| first.push_str(&format!("  {c}"))),
                // Which line each was about can't be told any more.
                _ => entry
                    .above
                    .extend(comments.by_ref().map(|c| format!("{}{c}", self.indent))),
            }
            entry.lines = new;
        }
    }

    /// Its lines; none if there's nothing in it. None if they wouldn't be read back as what it holds.
    pub fn write(&self) -> Option<Vec<String>> {
        if self.entries.is_empty() {
            return Some(Vec::new());
        }
        let entries = self.entries.iter().flat_map(|e| e.above.iter().chain(&e.lines));
        let lines: Vec<String> = std::iter::once(&self.head)
            .chain(entries)
            .chain(&self.below)
            .cloned()
            .collect();
        let read = yaml::load(&lines.join("\n")).ok()?;
        let (_, held) = read.as_map()?.iter().next()?;
        let same = matches!(held, Value::List(held) if held.iter().eq(self.entries.iter().map(|e| &e.value)));
        same.then_some(lines)
    }

    /// The entries that are text: for `requires`, the ids.
    pub fn texts(&self) -> Vec<String> {
        let texts = self.entries.iter().filter_map(|e| e.value.as_str());
        texts.map(str::to_owned).collect()
    }

    /// Those that aren't.
    pub fn others(&self) -> Vec<&Value> {
        let all = self.entries.iter().map(|e| &e.value);
        all.filter(|v| v.as_str().is_none()).collect()
    }

    /// Have these be the entries that are text. Those that stay keep their lines, and so does all that isn't text.
    pub fn set_texts(&mut self, texts: &[String]) {
        let had = self.texts();
        self.entries
            .retain(|e| e.value.as_str().is_none_or(|v| texts.iter().any(|t| t == v)));
        for new in texts.iter().filter(|t| !had.contains(t)) {
            self.entries.push(Listed {
                above: Vec::new(),
                lines: vec![format!("{}- {}", self.indent, render_str(new, false))],
                value: Value::Str(new.clone()),
            });
        }
    }

    /// Have the entries that are text as another list has them, where they're there too, with what's said beside them.
    /// Those that this one says something of itself stay.
    pub fn take_lines(&mut self, other: &List) {
        for entry in &mut self.entries {
            let theirs = other.entries.iter().find(|e| e.value == entry.value);
            let Some(theirs) = theirs.filter(|_| comments_in(&entry.lines).is_empty() && entry.above.is_empty()) else {
                continue;
            };
            let mut one = List {
                indent: self.indent.clone(),
                entries: Vec::new(),
                head: String::new(),
                below: Vec::new(),
            };
            one.adopt(other, theirs);
            if let Some(made) = one.entries.pop() {
                *entry = made;
            }
        }
    }

    fn place_of(&self, kind: WaitKind, text: &str) -> Option<usize> {
        let named = |e: &Listed| wait::named(&e.value).is_some_and(|(k, said)| k == kind.word() && said == Some(text));
        self.entries.iter().position(named)
    }

    /// Set these of a wait's other keys, each as it's to be written, or take them away. One that isn't there is added at the end. Its other lines stay.
    pub fn set_wait(&mut self, kind: WaitKind, text: &str, more: &[(&str, Option<String>)]) -> Option<()> {
        let at = self.place_of(kind, text);
        let under = format!("{}    ", self.indent);
        let mut lines = match at {
            Some(at) => self.entries.get(at)?.lines.clone(),
            None => vec![
                format!("{}- {kind}:", self.indent),
                format!("{under}{}: {}", kind.text_key(), kind.written(text)),
            ],
        };
        let is_key = |line: &str, key: &str| field_of(line.trim_start()) == Some(key);
        // As deep as its text is.
        let beside = lines.iter().find(|l| is_key(l, kind.text_key()));
        let under = beside.map_or(under, |l| indent_of(l).to_owned());
        for (key, said) in more {
            let line = lines.iter().position(|l| is_key(l, key));
            match (line, said) {
                (Some(n), Some(said)) => {
                    let line = lines.get_mut(n)?;
                    *line = format!("{}{key}: {said}{}", indent_of(line), comment_of(line));
                }
                (Some(n), None) => drop(lines.remove(n)),
                (None, Some(said)) => lines.push(format!("{under}{key}: {said}")),
                (None, None) => {}
            }
        }
        let value = match yaml::load(&lines.join("\n")).ok()? {
            Value::List(mut one) if one.len() == 1 => one.pop()?,
            _ => return None,
        };
        match at {
            Some(at) => {
                let entry = self.entries.get_mut(at)?;
                (entry.lines, entry.value) = (lines, value);
            }
            None => self.entries.push(Listed {
                above: Vec::new(),
                lines,
                value,
            }),
        }
        Some(())
    }

    pub fn end_wait(&mut self, kind: WaitKind, text: &str) -> Option<()> {
        let at = self.place_of(kind, text)?;
        self.entries.remove(at);
        Some(())
    }

    /// An entry of another list, with its comments, as deep as those here.
    fn adopt(&mut self, from: &List, entry: &Listed) {
        let move_over = |line: &String| match line.strip_prefix(from.indent.as_str()) {
            Some(rest) => format!("{}{rest}", self.indent),
            None => line.clone(),
        };
        let moved = Listed {
            above: entry.above.iter().map(move_over).collect(),
            lines: entry.lines.iter().map(move_over).collect(),
            value: entry.value.clone(),
        };
        self.entries.push(moved);
    }

    /// What two sides made of a list that has entries which aren't text; `texts` are what they made of those that are.
    /// None where they want different things: both changed one entry, or one changed what the other took out.
    pub fn merged(was: &List, mine: &List, other: &List, texts: &[String]) -> Option<List> {
        let kind = |v: &Value| wait::named(v).map(|(kind, _)| kind);
        let [before, ours, theirs] = [was, mine, other].map(List::others);
        let same = ours.len() == theirs.len() && ours.iter().all(|v| theirs.contains(v));
        if !same {
            let gone = before.iter().filter(|v| !ours.contains(v) && !theirs.contains(v));
            let new: Vec<_> = ours.iter().chain(&theirs).filter(|v| !before.contains(v)).collect();
            if gone.into_iter().any(|g| new.iter().any(|n| kind(n) == kind(g))) {
                return None;
            }
        }
        let mut out = mine.clone();
        out.set_texts(texts);
        out.entries
            .retain(|e| e.value.as_str().is_some() || theirs.contains(&&e.value) || !before.contains(&&e.value));
        let added = other.entries.iter().filter(|e| e.value.as_str().is_none());
        for entry in added.filter(|e| !before.contains(&&e.value) && !ours.contains(&&e.value)) {
            out.adopt(other, entry);
        }
        // Each side may have said the same thing of another day.
        let names: Vec<_> = out.others().into_iter().filter_map(wait::named).collect();
        let twice = |n: usize| {
            names
                .get(n)
                .is_some_and(|a| a.1.is_some() && names.iter().skip(n + 1).any(|b| a == b))
        };
        (same || !(0..names.len()).any(twice)).then_some(out)
    }
}
