//! Changing item files with the smallest diff that does the job.
//!
//! An edit touches only the lines it must: the one frontmatter line of the field it changes, the
//! `- Requires:` item under `## Links`, or a paragraph appended to `## Notes`. Everything else in the
//! file is left byte for byte, so a status change reviews as a one-line diff.

use crate::format::place::name_of;
use std::{fmt, ops::Range, str};

use jiff::civil::Date;
use similar::{ChangeTag, TextDiff};
use thiserror::Error;

use crate::{
    NAME,
    change::list::{self, List},
    change::three_way::{self, Marks},
    format::docs::mask_fences,
    format::front::{self, Entry, Field},
    format::parse::{self, is_requires_line},
    format::wait::WaitKind,
    format::yaml::{self, Value, render_str},
    storage::Storage,
    storage::files::FileError,
    text,
};

const WRAP_AT: usize = 120;

#[derive(Debug, Error)]
pub enum DocError {
    #[error(transparent)]
    File(#[from] FileError),
    #[error("{0} isn't there any more")]
    Gone(String),
    #[error("{0} isn't UTF-8 text, so it can't be edited; `{NAME} check` says where")]
    NotText(String),
    #[error("{0}: no frontmatter; the file must start with a '---' block")]
    NoFrontmatter(String),
    #[error("{name} has no '## {section}' section (it has: {have}); pass --create to add it")]
    NoSection {
        name: String,
        section: String,
        have: String,
    },
}

// -- a file's text --------------------------------------------------------------------------------

/// The field that a line of frontmatter starts: `status` for `status: todo`, `status : todo` and
/// `"status": todo`, which YAML takes as one.
pub(crate) fn field_of(line: &str) -> Option<&str> {
    let quoted = ['"', '\''].iter().find_map(|q| line.strip_prefix(*q)?.split_once(*q));
    let (name, rest) = match quoted {
        Some((name, rest)) => (name, rest.trim_start().strip_prefix(':')?),
        None => line.split_once(':').map(|(name, rest)| (name.trim_end(), rest))?,
    };
    let word = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
    let ends = rest.is_empty() || rest.starts_with([' ', '\t']);
    (word && ends && name.chars().all(|c| text::is_word(c) || c == '-')).then_some(name)
}

/// Where a field of the frontmatter ends, by the line it starts on. It goes on over indented lines, the entries
/// of a list, and what closes one. A comment is the field's only if more of the field comes after it.
pub(crate) fn end_of(front: &[impl AsRef<str>], start: usize) -> usize {
    let mut end = start + 1;
    let mut noted = false; // since the last line that's surely the field's
    for (n, line) in front.iter().enumerate().skip(start + 1) {
        let line = line.as_ref();
        let says_nothing = line.trim().is_empty() || is_comment(line);
        if line.starts_with('#') || noted && says_nothing {
            noted = true;
        } else if line.trim().is_empty() || line.starts_with([' ', '\t', '-', ']', '}']) {
            end = n + 1;
            noted = false;
        } else {
            break;
        }
    }
    end
}

/// Whether a field's list has its entries on lines of their own, not in brackets.
fn is_in_lines(lines: &[String]) -> bool {
    let rest = lines.iter().skip(1).filter(|l| !is_comment(l) && !l.trim().is_empty());
    rest.map(|l| l.trim_start())
        .next()
        .is_some_and(|l| l == "-" || l.starts_with("- "))
}

/// An estimate that has each part on a line of its own, with these in their place and all else as it was. None if it
/// isn't written so.
fn estimate_in_lines(lines: &[String], total: &str, remaining: Option<&str>) -> Option<Vec<String>> {
    let (first, rest) = lines.split_first()?;
    if first.split_once(':')?.1.trim_start().starts_with(|c| c != '#') {
        return None;
    }
    let mut out = vec![first.clone()];
    let (mut has_total, mut has_remaining) = (false, false);
    let part = |line: &str, name: &str, value: &str| {
        let space = line.len() - line.trim_start().len();
        format!("{}{name}: {value}{}", text::slice_to(line, space), comment_of(line))
    };
    let mut at_total = 0;
    for line in rest {
        if is_comment(line) || line.trim().is_empty() {
            out.push(line.clone());
            continue;
        }
        match line.split_once(':')?.0.trim() {
            "total" if !has_total => {
                has_total = true;
                out.push(part(line, "total", total));
                at_total = out.len();
            }
            "remaining" if !has_remaining => {
                has_remaining = true;
                match remaining {
                    Some(left) => out.push(part(line, "remaining", left)),
                    None => out.extend(
                        Some(comment_of(line).trim())
                            .filter(|c| !c.is_empty())
                            .map(|c| format!("  {c}")),
                    ),
                }
            }
            _ => return None,
        }
    }
    if let Some(left) = remaining.filter(|_| !has_remaining) {
        let space = out
            .get(at_total.checked_sub(1)?)
            .map(|l| l.len() - l.trim_start().len())?;
        out.insert(at_total, format!("{}remaining: {left}", " ".repeat(space)));
    }
    has_total.then_some(out)
}

/// Whether a line of frontmatter is only a comment.
pub(crate) fn is_comment(line: &str) -> bool {
    line.trim_start().starts_with('#')
}

/// Every comment in these lines of frontmatter, each without the space before it.
pub(crate) fn comments_in(lines: &[String]) -> Vec<&str> {
    let of = |l| if is_comment(l) { l } else { comment_of(l) };
    lines
        .iter()
        .map(|l| of(l.as_str()).trim())
        .filter(|c| !c.is_empty())
        .collect()
}

/// The comment that a line of frontmatter ends with, and the space before it.
pub(crate) fn comment_of(line: &str) -> &str {
    let mut quote = None;
    let mut before = ' '; // what a quote opens after: one inside a word is only a letter
    let mut letters = line.char_indices().peekable();
    while let Some((at, c)) = letters.next() {
        match quote {
            Some('"') if c == '\\' => drop(letters.next()),
            // Two in single quotes are one of what they hold.
            Some('\'') if c == '\'' && letters.next_if(|(_, n)| *n == '\'').is_some() => {}
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '#' && text::slice_to(line, at).ends_with([' ', '\t']) => {
                return text::slice_from(line, text::slice_to(line, at).trim_end().len());
            }
            None if matches!(c, '"' | '\'') && matches!(before, ' ' | ':' | ',' | '[' | '{') => quote = Some(c),
            None => {}
        }
        if !c.is_whitespace() {
            before = c;
        }
    }
    ""
}

/// A text file's contents with Unix line endings, and how to write them back as they were.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Text {
    pub text: String,
    windows: bool,
    /// Characters in `text` stand for bytes that weren't UTF-8.
    stand_ins: bool,
    /// It starts with a byte order mark, which isn't in `text`.
    marked: bool,
    /// If its lines don't all end the same way: what it said, and whether each line ends as Windows' do.
    mixed: Option<(String, Vec<bool>)>,
}

const MARK: char = '\u{feff}';

/// What stands for byte 0 of those that aren't UTF-8: the end of the last private-use plane.
const STAND_IN: u32 = 0x10_FE00;

impl Text {
    /// None if it isn't UTF-8.
    pub fn decode(data: &[u8]) -> Option<Text> {
        let whole = str::from_utf8(data).ok()?;
        let text = whole.strip_prefix(MARK).unwrap_or(whole);
        let marked = text.len() < whole.len();
        if !text.contains('\r') {
            return Some(Text {
                text: text.to_owned(),
                marked,
                ..Text::default()
            });
        }
        let ends: Vec<bool> = text
            .split_inclusive('\n')
            .filter(|l| l.ends_with('\n'))
            .map(|l| l.ends_with("\r\n"))
            .collect();
        let windows = ends.first().copied().unwrap_or_default();
        let plain = text.replace("\r\n", "\n");
        let mixed = ends.iter().any(|end| *end != windows).then(|| (plain.clone(), ends));
        Some(Text {
            text: plain,
            windows,
            marked,
            mixed,
            stand_ins: false,
        })
    }

    /// Any file's text, with a character standing in for each byte that isn't UTF-8, to change the rest
    /// of it and leave those as they are. None in the freak case that it uses those characters itself.
    pub(crate) fn read_any(data: &[u8]) -> Option<Text> {
        if let Some(text) = Text::decode(data) {
            return Some(text);
        }
        let mut text = String::with_capacity(data.len());
        for chunk in data.utf8_chunks() {
            if chunk.valid().chars().any(|c| stands_for(c).is_some()) {
                return None;
            }
            text.push_str(chunk.valid());
            text.extend(
                chunk
                    .invalid()
                    .iter()
                    .filter_map(|b| char::from_u32(STAND_IN + u32::from(*b))),
            );
        }
        Some(Text {
            stand_ins: true,
            ..Text::decode(text.as_bytes())?
        })
    }

    /// Other text, to go in the same file.
    pub fn holding(&self, text: String) -> Text {
        Text { text, ..self.clone() }
    }

    /// The text with its lines ending as they did; new ones, as the first does.
    fn ended(&self) -> String {
        let Some((before, ends)) = &self.mixed else {
            return if self.windows {
                self.text.replace('\n', "\r\n")
            } else {
                self.text.clone()
            };
        };
        let mut out = String::with_capacity(self.text.len() + ends.len());
        for change in TextDiff::from_lines(before.as_str(), self.text.as_str()).iter_all_changes() {
            if change.tag() == ChangeTag::Delete {
                continue;
            }
            let windows = change.old_index().and_then(|n| ends.get(n)).unwrap_or(&self.windows);
            match change.value().strip_suffix('\n').filter(|_| *windows) {
                Some(line) => out.extend([line, "\r\n"]),
                None => out.push_str(change.value()),
            }
        }
        out
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut text = self.ended();
        if self.marked {
            text.insert(0, MARK);
        }
        if !self.stand_ins {
            return text.into_bytes();
        }
        let mut out = Vec::with_capacity(text.len());
        for c in text.chars() {
            match stands_for(c) {
                Some(byte) => out.push(byte),
                None => out.extend(c.encode_utf8(&mut [0; 4]).bytes()),
            }
        }
        out
    }
}

fn stands_for(c: char) -> Option<u8> {
    u32::from(c).checked_sub(STAND_IN).and_then(|n| u8::try_from(n).ok())
}

// -- two edits at once ----------------------------------------------------------------------------

const OURS: &str = "<<<<<<< yours";
const THEIRS: &str = ">>>>>>> on disk";

/// What two people made of the same text, as a merge of an item's file makes it: both changes, and true; or,
/// where they changed the same lines, both versions between markers, and false.
pub(crate) fn merge(base: &str, ours: &str, theirs: &str) -> three_way::MergedText {
    let marks = Marks {
        size: 7,
        ours: text::slice_from(OURS, 8),
        theirs: text::slice_from(THEIRS, 8),
    };
    three_way::merge_text(base, ours, theirs, &marks)
}

/// Whether two versions are still marked in a text, as `merge` marks them.
pub(crate) fn is_marked(text: &str) -> bool {
    text.lines().any(|l| l == OURS || l == THEIRS)
}

// -- an item's file -------------------------------------------------------------------------------

/// A value for a frontmatter field, written the way a person would: one line, plain where YAML allows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum FieldValue {
    Text(String),
    Date(Date),
    List(Vec<String>),
    Estimate { total: String, remaining: Option<String> },
}

impl fmt::Display for FieldValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FieldValue::Text(value) => f.write_str(&render_str(value, false)),
            FieldValue::Date(date) => write!(f, "{date}"), // unquoted, as every YAML reader takes one
            FieldValue::List(values) => write!(f, "[{}]", text::join(values.iter().map(|v| render_str(v, true)), ", ")),
            FieldValue::Estimate { total, remaining: None } => write!(f, "{{total: {total}}}"),
            FieldValue::Estimate {
                total,
                remaining: Some(left),
            } => write!(f, "{{total: {total}, remaining: {left}}}"),
        }
    }
}

/// A requirement, as the `- Requires:` line shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Link {
    pub id: String,
    pub title: String,
    pub path: String,
}

/// The `- Requires:` list item for some links, wrapped onto indented lines.
pub(crate) fn requires_item(links: &[Link]) -> Vec<String> {
    wrapped_requires(
        links
            .iter()
            .map(|link| format!("[{}: {}]({})", link.id, link.title, link.path)),
    )
}

/// The same, of links already written.
pub(crate) fn wrapped_requires(links: impl Iterator<Item = String>) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for part in links {
        match lines.last_mut() {
            None => lines.push(format!("- Requires: {part}")),
            Some(last) if last.chars().count() + 2 + part.chars().count() <= WRAP_AT => {
                last.push_str(", ");
                last.push_str(&part);
            }
            Some(last) => {
                last.push(',');
                lines.push(format!("  {part}"));
            }
        }
    }
    lines
}

/// One item file, split into frontmatter lines and body, ready to edit.
#[derive(Debug, Clone)]
pub(crate) struct Doc {
    /// Where it is, under the plan's directory.
    pub place: String,
    /// What the file held when it was read; None for a new one.
    original: Option<Vec<u8>>,
    shape: Text,
    front: Vec<String>,
    pub body: String,
}

impl Doc {
    pub fn load(storage: &dyn Storage, place: &str) -> Result<Doc, DocError> {
        let data = storage
            .read(place)?
            .ok_or_else(|| DocError::Gone(name_of(place).to_owned()))?;
        let shape = Text::decode(&data).ok_or_else(|| DocError::NotText(name_of(place).to_owned()))?;
        let text = shape.text.clone();
        Doc::holding(place, Some(data), shape, &text)
    }

    /// A document for a file to hold `text`. `original` is what it held when that was read.
    pub fn edited(place: &str, original: Option<Vec<u8>>, text: &str) -> Result<Doc, DocError> {
        let shape = original.as_deref().and_then(Text::decode).unwrap_or_default();
        Doc::holding(place, original, shape, text)
    }

    fn holding(place: &str, original: Option<Vec<u8>>, shape: Text, text: &str) -> Result<Doc, DocError> {
        let text = text.trim_start_matches(MARK);
        let (front, body) = parse::parts(text).ok_or_else(|| DocError::NoFrontmatter(name_of(place).to_owned()))?;
        // Front matter with nothing in it has no lines, not one empty one.
        let front = if front.is_empty() {
            Vec::new()
        } else {
            front.split('\n').map(str::to_owned).collect()
        };
        Ok(Doc {
            place: place.to_owned(),
            original,
            shape,
            front,
            body: body.to_owned(),
        })
    }

    /// A file's bytes by themselves; None if they aren't an item's.
    pub(crate) fn of_bytes(data: &[u8]) -> Option<Doc> {
        let shape = Text::decode(data)?;
        let text = shape.text.clone();
        Doc::holding("", Some(data.to_vec()), shape, &text).ok()
    }

    /// One with nothing in it.
    pub fn empty() -> Doc {
        Doc {
            place: String::new(),
            original: None,
            shape: Text::default(),
            front: Vec::new(),
            body: String::new(),
        }
    }

    pub fn text(&self) -> String {
        format!("---\n{}\n---\n{}", self.front.join("\n"), self.body)
    }

    /// What the file held, and what it's to hold.
    pub(crate) fn into_change(self) -> (String, Option<Vec<u8>>, Vec<u8>) {
        let bytes = self.shape.holding(self.text()).bytes();
        (self.place, self.original, bytes)
    }

    // -- frontmatter -----------------------------------------------------------------------------

    /// A field's lines.
    fn span(&self, field: &str) -> Option<Range<usize>> {
        let start = self.front.iter().rposition(|l| field_of(l) == Some(field))?;
        Some(start..end_of(&self.front, start))
    }

    pub fn front(&self) -> &[String] {
        &self.front
    }

    /// A field's lines, as they're written; none if it isn't there.
    pub fn lines_of(&self, field: &str) -> Vec<String> {
        self.span(field)
            .and_then(|at| self.front.get(at))
            .unwrap_or_default()
            .to_vec()
    }

    /// Where a field is, or where it would go: after the last one there that's written before it.
    fn span_or_place(&self, field: &str) -> Range<usize> {
        self.span(field).unwrap_or_else(|| {
            let rank = Field::rank(field);
            let before = Field::NAMES.iter().take_while(|f| Field::rank(f) < rank);
            let at = before.filter_map(|f| self.span(f)).map(|s| s.end).max().unwrap_or(0);
            at..at
        })
    }

    /// Put these lines in the place of a field's.
    pub(crate) fn put_lines(&mut self, field: &str, lines: Vec<String>) {
        let at = self.span_or_place(field);
        self.front.splice(at, lines);
    }

    /// Set a field, or remove it. A comment after it stays, and so do those between a list's entries. What `requires`
    /// has that isn't an id isn't told here, and is kept.
    pub(crate) fn set(&mut self, entry: Entry) {
        let key = entry.key();
        let lines = self.lines_of(key.name());
        if let Entry::Requires(ids) = &entry {
            let changed = List::read(key.name(), &lines).and_then(|mut list| {
                list.set_texts(ids);
                list.spread();
                list.write()
            });
            if let Some(lines) = changed {
                self.put_lines(key.name(), lines);
                return;
            }
            // One written so that it can't be put back is left as it is, and then doesn't match the body's links,
            // so the change is refused.
            if self.get(key).is_some_and(|v| v.has_others()) {
                return;
            }
        }
        let value = entry.value();
        let more = lines.get(1..).unwrap_or_default();
        let mut above = Vec::new();
        if let Some(FieldValue::List(values)) = &value
            && !comments_in(more).is_empty()
        {
            let written = List::read(key.name(), &lines).filter(|_| is_in_lines(&lines));
            let changed = written.and_then(|mut list| {
                list.set_texts(values);
                list.write()
            });
            if let Some(lines) = changed {
                self.put_lines(key.name(), lines);
                return;
            }
            above = comments_in(more).into_iter().map(str::to_owned).collect();
        }
        if let Some(FieldValue::Estimate { total, remaining }) = &value
            && !comments_in(more).is_empty()
        {
            if let Some(lines) = estimate_in_lines(&lines, total, remaining.as_deref()) {
                self.put_lines(key.name(), lines);
                return;
            }
            above = comments_in(more).into_iter().map(str::to_owned).collect();
        }
        let comment = self
            .span(key.name())
            .and_then(|at| self.front.get(at.start))
            .map_or("", |l| comment_of(l));
        let new = value.map(|v| front::line(key, v, comment));
        self.put_lines(key.name(), above.into_iter().chain(new).collect());
    }

    /// Have it wait for this, with these other keys set or, where there's
    /// nothing for one, taken away. Any others stay. Whether it could be.
    pub(crate) fn set_wait(&mut self, kind: WaitKind, text: &str, more: &[(&str, Option<String>)]) -> bool {
        self.change_requires(|list| list.set_wait(kind, text, more))
    }

    /// Have it wait for this no longer. Whether it did.
    pub(crate) fn end_wait(&mut self, kind: WaitKind, text: &str) -> bool {
        self.change_requires(|list| list.end_wait(kind, text))
    }

    fn change_requires(&mut self, change: impl FnOnce(&mut List) -> Option<()>) -> bool {
        let name = Field::Requires.name();
        let changed = List::read(name, &self.lines_of(name)).and_then(|mut list| {
            list.spread();
            change(&mut list)?;
            list.write()
        });
        let made = changed.is_some();
        changed.into_iter().for_each(|lines| self.put_lines(name, lines));
        made
    }

    /// Write `requires` as hark does, if it isn't: an entry on each line. Whether it was changed.
    pub(crate) fn put_in_shape(&mut self) -> bool {
        let name = Field::Requires.name();
        let new = list::in_shape(&self.lines_of(name));
        let changed = new.is_some();
        new.into_iter().for_each(|lines| self.put_lines(name, lines));
        changed
    }

    /// A field's value, by its key or, for one that isn't hark's, its name.
    pub fn get(&self, key: impl AsRef<str>) -> Option<Value> {
        yaml::load(&self.front.join("\n")).ok()?.as_map()?.get(key).cloned()
    }

    /// The text in a list in the file as it is now, which may be newer than the plan it's being changed in.
    pub fn list(&self, key: impl AsRef<str>) -> Vec<String> {
        let value = self.get(key).unwrap_or(Value::Null);
        value.strings().into_iter().map(str::to_owned).collect()
    }

    // -- body ------------------------------------------------------------------------------------

    /// The body's lines, and which of them are the `## heading` section: the heading line to its end.
    fn section(&self, heading: &str) -> (Vec<String>, Option<Range<usize>>) {
        let masked = mask_fences(&self.body);
        let lines: Vec<&str> = masked.split('\n').collect();
        let start = lines
            .iter()
            .position(|l| l.strip_prefix("## ").is_some_and(|h| h.trim_end() == heading));
        let end = |start| {
            let next = lines
                .iter()
                .skip(start + 1)
                .position(|l| l.starts_with("# ") || l.starts_with("## "));
            next.map_or(lines.len(), |n| start + 1 + n)
        };
        (
            self.body.split('\n').map(str::to_owned).collect(),
            start.map(|s| s..end(s)),
        )
    }

    /// Rewrite the `- Requires:` item under `## Links` to match `links`, or remove it.
    pub(crate) fn set_requires_item(&mut self, links: &[Link]) {
        self.put_requires_lines(requires_item(links));
    }

    /// The `- Requires:` item under `## Links`, as it's written: where it is in the body's lines.
    fn requires_at(lines: &[String], section: &Range<usize>) -> Option<Range<usize>> {
        let item = (section.start + 1..section.end).find(|n| lines.get(*n).is_some_and(|l| is_requires_line(l)))?;
        let goes_on = |l: &&String| l.starts_with([' ', '\t']) && !l.trim().is_empty();
        let more = lines
            .iter()
            .take(section.end)
            .skip(item + 1)
            .take_while(goes_on)
            .count();
        Some(item..item + 1 + more)
    }

    pub(crate) fn requires_lines(&self) -> Vec<String> {
        let (lines, section) = self.section("Links");
        section
            .and_then(|s| lines.get(Doc::requires_at(&lines, &s)?))
            .unwrap_or_default()
            .to_vec()
    }

    pub(crate) fn put_requires_lines(&mut self, new: Vec<String>) {
        let (mut lines, section) = self.section("Links");
        let blank = |l: Option<&String>| l.is_some_and(|l| l.trim().is_empty());
        let Some(section) = section else {
            if !new.is_empty() {
                trim_end(&mut lines);
                lines.extend(["", "## Links", ""].map(str::to_owned));
                lines.extend(new);
                lines.push(String::new());
                self.body = lines.join("\n");
            }
            return;
        };
        let inside = section.start + 1..section.end;
        let find = |wanted: &dyn Fn(&str) -> bool| inside.clone().find(|n| lines.get(*n).is_some_and(|l| wanted(l)));
        if let Some(at) = Doc::requires_at(&lines, &section) {
            let (item, removed) = (at.start, new.is_empty());
            lines.splice(at, new);
            // Removing the only item can leave two blank lines where one stood.
            if removed && item > 0 && blank(lines.get(item)) && blank(lines.get(item - 1)) {
                lines.remove(item);
            }
        } else if new.is_empty() {
            return;
        } else if let Some(first) = find(&|l| !l.trim().is_empty()) {
            lines.splice(first..first, new); // other items already: this one goes first, in the same list
        } else {
            lines.splice(inside, framed(new)); // an empty section
        }
        self.body = lines.join("\n");
    }

    /// What's under `## name`; nothing if it isn't there.
    pub fn section_text(&self, name: &str) -> String {
        let (lines, Some(section)) = self.section(name) else {
            return String::new();
        };
        let inside = lines.get(section.start + 1..section.end).unwrap_or_default();
        format!("{}\n", inside.join("\n").trim_matches('\n'))
    }

    pub(crate) fn section_names(&self) -> Vec<String> {
        mask_fences(&self.body)
            .split('\n')
            .filter_map(|l| l.strip_prefix("## "))
            .map(|l| l.trim_end().to_owned())
            .collect()
    }

    /// The body's lines, and where `## name` is in them. A new section goes before `## Links`, which
    /// stays last.
    fn section_or_new(&mut self, name: &str, create: bool) -> Result<(Vec<String>, Range<usize>), DocError> {
        if let (lines, Some(section)) = self.section(name) {
            return Ok((lines, section));
        }
        if !create {
            let have = self.section_names();
            let have = if have.is_empty() {
                "none".to_owned()
            } else {
                have.join(", ")
            };
            return Err(DocError::NoSection {
                name: name_of(&self.place).to_owned(),
                section: name.to_owned(),
                have,
            });
        }
        let (mut lines, links) = self.section("Links");
        let heading = [format!("## {name}"), String::new()];
        let start = match links {
            Some(links) => {
                lines.splice(links.start..links.start, heading);
                links.start
            }
            None => {
                trim_end(&mut lines);
                lines.push(String::new());
                lines.extend(heading);
                lines.len() - 2
            }
        };
        Ok((lines, start..start + 2))
    }

    /// Replace everything under `## name`, up to the next heading, with `text`.
    pub(crate) fn set_section(&mut self, name: &str, text: &str, create: bool) -> Result<(), DocError> {
        let (mut lines, section) = self.section_or_new(name, create)?;
        let content = if text.trim().is_empty() {
            vec![String::new()]
        } else {
            framed(lines_of(text))
        };
        lines.splice(section.start + 1..section.end, content);
        self.body = lines.join("\n");
        Ok(())
    }

    /// Add a paragraph at the end of `## name`, after a blank line.
    pub(crate) fn append_to_section(&mut self, name: &str, paragraph: &str, create: bool) -> Result<(), DocError> {
        let (mut lines, section) = self.section_or_new(name, create)?;
        let inside = section.start + 1..section.end;
        let last = inside
            .clone()
            .rev()
            .find(|n| lines.get(*n).is_some_and(|l| !l.trim().is_empty()));
        let content = lines_of(paragraph);
        match last {
            None => drop(lines.splice(inside, framed(content))),
            Some(last) => drop(lines.splice(last + 1..last + 1, std::iter::once(String::new()).chain(content))),
        }
        self.body = lines.join("\n");
        Ok(())
    }

    /// Add a line at the end of a list that is a section, made if it's missing.
    pub(crate) fn append_line(&mut self, name: &str, line: &str) -> Result<(), DocError> {
        let (mut lines, section) = self.section_or_new(name, true)?;
        let inside = section.start + 1..section.end;
        let mut before = lines.get(inside.clone()).unwrap_or_default().iter();
        let Some(last) = before.rposition(|l| !l.trim().is_empty()) else {
            return self.append_to_section(name, line, true);
        };
        let last = inside.start + last;
        let is_item = lines.get(last).is_some_and(|l| l.starts_with(['-', '*']));
        let new = (!is_item).then(String::new).into_iter().chain([line.to_owned()]);
        lines.splice(last + 1..last + 1, new);
        self.body = lines.join("\n");
        Ok(())
    }

    /// Replace everything after the frontmatter. The body keeps the format's leading blank line.
    pub(crate) fn set_body(&mut self, text: &str) {
        self.body = format!("\n{}\n", text.trim_matches('\n'));
    }

    /// Make the first `# ` heading `# <id>: <title>` from the frontmatter, adding it if missing. What was typed on its
    /// line before it goes under it.
    pub(crate) fn sync_heading(&mut self) {
        let said = |field| self.get(field).map(|v| v.to_string()).unwrap_or_default();
        let heading = format!("# {}: {}", said(Field::Id), said(Field::Title));
        let mut lines: Vec<String> = self.body.split('\n').map(str::to_owned).collect();
        let first = lines.iter_mut().find(|l| !l.trim().is_empty());
        if let Some(line) = first.filter(|l| !l.starts_with("# "))
            && let Some(typed) = line.trim_end().strip_suffix(&heading)
        {
            *line = format!("{heading}\n\n{}", typed.trim_end());
            self.body = lines.join("\n");
            return;
        }
        match self.heading_at().and_then(|n| lines.get_mut(n)) {
            Some(line) => *line = heading,
            None => {
                let first = lines.iter().position(|l| !l.trim().is_empty()).unwrap_or(lines.len());
                lines.splice(first..first, [heading, String::new()]);
            }
        }
        self.body = lines.join("\n");
    }

    /// Which line of the body is its heading.
    fn heading_at(&self) -> Option<usize> {
        mask_fences(&self.body).split('\n').position(|l| l.starts_with("# "))
    }

    /// The heading, as it is.
    pub(crate) fn heading(&self) -> Option<&str> {
        self.body.split('\n').nth(self.heading_at()?)
    }

    /// Put these lines in the heading's place.
    pub(crate) fn put_heading(&mut self, with: &[String]) {
        if let Some(at) = self.heading_at() {
            let lines: Vec<&str> = self.body.split('\n').collect();
            let (before, rest) = lines.split_at(at);
            let with = with.iter().map(String::as_str);
            let all = before.iter().copied().chain(with).chain(rest.iter().skip(1).copied());
            self.body = text::join(all, "\n");
        }
    }
}

fn lines_of(text: &str) -> Vec<String> {
    text.trim_matches('\n').split('\n').map(str::to_owned).collect()
}

/// Lines with a blank one before and after.
fn framed(lines: Vec<String>) -> Vec<String> {
    let blank = || std::iter::once(String::new());
    blank().chain(lines).chain(blank()).collect()
}

fn trim_end(lines: &mut Vec<String>) {
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn doc(front: &str, body: &str) -> Doc {
        Doc::edited("tasks/000/T00001-a.md", None, &format!("---\n{front}\n---\n{body}")).unwrap()
    }

    fn link(n: usize) -> Link {
        Link {
            id: format!("T0000{n}"),
            title: "x".repeat(40),
            path: format!("T0000{n}-x.md"),
        }
    }

    #[test]
    fn fields_go_in_order_and_replace_every_line_of_the_old() {
        let mut d = doc(
            "id: T00001\ntitle: A\n# a comment\nstatus: todo\nrequires:\n- T00002\n\n- T00003\nestimate: {total: 1d}",
            "",
        );
        d.set(Entry::Requires(vec!["T00002".into(), "a, b".into()]));
        d.set(Entry::Parent(Some("T00009".into())));
        d.set(Entry::Estimate(None));
        d.set(Entry::Labels(Vec::new()));
        d.set(Entry::Finished(Some(jiff::civil::date(2026, 1, 2))));
        let want = "id: T00001\ntitle: A\n# a comment\nstatus: todo\nparent: T00009\nrequires:\n- T00002\n- a, b\nfinished: 2026-01-02";
        assert_eq!(d.front.join("\n"), want);
    }

    #[test]
    fn the_requires_item_is_added_replaced_and_removed() {
        let mut d = doc("id: T00001", "\n# T00001: A\n\nText.\n\n");
        d.set_requires_item(&[link(2)]);
        let one = requires_item(&[link(2)]).join("\n");
        assert_eq!(d.body, format!("\n# T00001: A\n\nText.\n\n## Links\n\n{one}\n"));
        d.set_requires_item(&[link(2), link(3)]);
        assert!(d.body.contains(",\n  [T00003"), "{}", d.body);
        d.set_requires_item(&[]);
        assert_eq!(d.body, "\n# T00001: A\n\nText.\n\n## Links\n");
        d.body = "\n## Links\n\n- [x](y.md)\n".into();
        d.set_requires_item(&[link(2)]);
        assert_eq!(d.body, format!("\n## Links\n\n{one}\n- [x](y.md)\n"));
    }

    #[test]
    fn sections_are_made_before_the_links() {
        let mut d = doc("id: T00001", "\n# T00001: A\n\n```\n## Notes\n```\n\n## Links\n");
        assert!(matches!(
            d.set_section("Notes", "x", false),
            Err(DocError::NoSection { .. })
        ));
        d.append_to_section("Notes", "one", true).unwrap();
        d.append_to_section("Notes", "two\n", true).unwrap();
        assert_eq!(
            d.body,
            "\n# T00001: A\n\n```\n## Notes\n```\n\n## Notes\n\none\n\ntwo\n\n## Links\n"
        );
        d.set_section("Notes", "", false).unwrap();
        assert!(d.body.ends_with("## Notes\n\n## Links\n"));
    }

    #[test]
    fn line_endings_stay_as_they_were() {
        let kept = crate::storage::Memory::holding([("a.md", "---\r\nid: T00001\r\nstatus: todo\r\n---\r\n\r\nx\r\n")]);
        let mut d = Doc::load(&kept, "a.md").unwrap();
        d.set(Entry::Status(crate::format::item::Status::Done));
        assert_eq!(
            d.into_change().2,
            b"---\r\nid: T00001\r\nstatus: done\r\n---\r\n\r\nx\r\n"
        );
    }

    #[test]
    fn edits_made_at_once_are_merged_or_marked() {
        let base = "a\nb\nc\nd\ne\n";
        let three_way::MergedText { text: both, clean } = merge(base, "A\nb\nc\nd\ne\n", "a\nb\nc\nd\nE\n");
        assert_eq!(
            (both.as_str(), clean, is_marked(&both)),
            ("A\nb\nc\nd\nE\n", true, false)
        );
        let three_way::MergedText { text: clash, clean } = merge(base, "X\nb\nc\nd\ne\n", "Y\nb\nc\nd\ne\n");
        assert!(
            !clean && is_marked(&clash) && clash.contains('X') && clash.contains('Y'),
            "{clash}"
        );
        // A text that doesn't end a line still has its markers on lines of their own.
        let three_way::MergedText { text: clash, clean } = merge("a", "x", "y");
        assert_eq!(
            (clash.as_str(), clean),
            ("<<<<<<< yours\nx\n=======\ny\n>>>>>>> on disk", false)
        );
    }

    #[test]
    fn bytes_that_arent_text_go_back_as_they_were() -> Result<(), &'static str> {
        let data = b"one \xff two\r\n\xc3\x28 \xe2\x82 end\r\n";
        let text = Text::read_any(data).ok_or("unread")?;
        assert!(text.text.contains(" two\n") && Text::decode(data).is_none());
        assert_eq!(text.bytes(), data);
        assert_eq!(
            text.holding(text.text.replace("two", "2")).bytes(),
            b"one \xff 2\r\n\xc3\x28 \xe2\x82 end\r\n"
        );
        Ok(())
    }
}
