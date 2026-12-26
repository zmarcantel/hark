//! Merging an item that two branches changed, by what its lines mean. Git sees neighbouring lines and gives up;
//! here each field is merged by itself, lists as the sets that they are, and what's only a copy of a field, as
//! the heading and the `- Requires:` item are, is made from what came of it. Where the two want different
//! things there's no guess: that field, or that part of the body, is left with both between git's markers.

use std::{
    collections::{BTreeSet, HashSet},
    ops::Range,
    time::{Duration, Instant},
};

use similar::{Algorithm, DiffTag, capture_diff_slices_deadline};

use crate::{
    change::edit::{Doc, comments_in, field_of, wrapped_requires},
    change::list::List,
    format::front::{Entry, Field, Planned},
    format::ids::{Ids, split_any_name},
    format::item::Status,
    format::yaml::{self, Value},
    text,
};

/// How git wants a conflict marked: how long a marker is, and what the two sides are called.
#[derive(Debug, Clone, Copy)]
pub struct Marks<'m> {
    pub size: usize,
    pub ours: &'m str,
    pub theirs: &'m str,
}

impl Marks<'_> {
    pub(crate) fn around(&self, ours: Vec<String>, theirs: Vec<String>) -> Vec<String> {
        let line = |c: &str, name: &str| format!("{} {name}", c.repeat(self.size)).trim_end().to_owned();
        let start = std::iter::once(line("<", self.ours));
        start
            .chain(ours)
            .chain([line("=", "")])
            .chain(theirs)
            .chain([line(">", self.theirs)])
            .collect()
    }
}

/// What came of it.
#[derive(Debug, PartialEq, Eq)]
pub struct Merged {
    pub data: Vec<u8>,
    /// Whether nothing is left to settle.
    pub clean: bool,
}

const LISTS: [Field; 5] = [
    Field::Labels,
    Field::Requires,
    Field::Assignees,
    Field::Watchers,
    Field::Teams,
];

/// Merge two versions of an item, `base` being what both were made from: empty if each was made anew. None
/// if one of them can't be read as an item, so that only its lines can be merged.
pub fn merge(base: &[u8], ours: &[u8], theirs: &[u8], marks: &Marks<'_>) -> Option<Merged> {
    let read = |data: &[u8]| {
        let doc = Doc::of_bytes(data)?;
        yaml::load(&doc.front().join("\n")).ok()?.as_map()?;
        Some(doc)
    };
    let mut base = if base.is_empty() { Doc::empty() } else { read(base)? };
    let (mut ours, mut theirs) = (read(ours)?, read(theirs)?);
    // A comment is no field's, so there's no telling what to do with a change to one but by its place.
    let comments = |doc: &Doc| {
        doc.front()
            .iter()
            .filter(|l| l.starts_with('#'))
            .cloned()
            .collect::<Vec<_>>()
    };
    if comments(&theirs) != comments(&base) && comments(&theirs) != comments(&ours) {
        return None;
    }

    let mut conflicts = Vec::new();
    let mut out = ours.clone();
    for field in fields(&[&ours, &theirs, &base]) {
        match settle_field(&field, &base, &ours, &theirs) {
            Took::Ours => {}
            Took::Theirs => out.put_lines(&field, theirs.lines_of(&field)),
            Took::Made(entry) => out.set(entry),
            Took::Lines(lines) => out.put_lines(&field, lines),
            Took::Neither => conflicts.push(field),
        }
    }
    // When it ended, and what for, goes with how.
    if conflicts.iter().any(|f| f == Field::Status.name()) {
        for field in [Field::Started, Field::Finished, Field::Duplicate].map(Field::name) {
            if ours.get(field) != theirs.get(field) && !conflicts.iter().any(|f| f == field) {
                out.put_lines(field, ours.lines_of(field));
                conflicts.push(field.to_owned());
            }
        }
    }

    let conflicts: Vec<(String, Vec<String>)> = conflicts
        .into_iter()
        .map(|f| {
            let marked = marks.around(ours.lines_of(&f), theirs.lines_of(&f));
            (f, marked)
        })
        .collect();

    // The same in all three, what follows from the fields is nobody's change to the body. Two titles are left
    // to settle in the heading too, and only there: compared with the text, it could take in what's under it.
    let names = [Field::Id, Field::Title].map(Field::name);
    let differ = |f: &&str| ours.get(f) != theirs.get(f) || ours.get(f) != base.get(f);
    let mut headings = None;
    if names.iter().any(differ) {
        if conflicts.iter().any(|(f, _)| names.contains(&f.as_str())) {
            let heading = |doc: &Doc| {
                let mut doc = doc.clone();
                doc.sync_heading();
                doc.heading().map(str::to_owned).into_iter().collect()
            };
            headings = Some(marks.around(heading(&ours), heading(&theirs)));
        }
        for doc in [&mut base, &mut ours, &mut theirs] {
            names.iter().for_each(|f| doc.put_lines(f, out.lines_of(f)));
            doc.sync_heading();
        }
    }
    let (was, mine, other) = (base.requires_lines(), ours.requires_lines(), theirs.requires_lines());
    if mine != other || mine != was {
        let one = if other == was || other == mine {
            mine
        } else if mine == was {
            other
        } else {
            let ids = Ids::new(
                split_any_name(&format!("{}-x.md", out.get(Field::Id)?)).map(|(prefix, _, _)| prefix.to_owned())?,
            );
            let [was, mine, other] = [was, mine, other].map(|lines| links(&lines.join(" "), &ids));
            let find =
                |of: &[(String, String)], id: &str| of.iter().find(|(i, _)| i == id).map(|(_, link)| link.clone());
            let link = |id: String| match (find(&was, &id), find(&mine, &id), find(&other, &id)) {
                (was, Some(mine), Some(other)) => Some(if Some(&mine) == was.as_ref() { other } else { mine }),
                (_, mine, other) => mine.or(other),
            };
            wrapped_requires(out.list(Field::Requires).into_iter().filter_map(link))
        };
        for doc in [&mut base, &mut ours, &mut theirs] {
            doc.put_requires_lines(one.clone());
        }
    }

    let MergedText { text: body, clean } = merge_text(&base.body, &ours.body, &theirs.body, marks);
    out.body = body;
    if let Some(marked) = headings {
        out.put_heading(&marked);
    }
    // Each goes in before those that are already there, so that none lands between another's markers.
    let clean = clean && conflicts.is_empty();
    let mut conflicts = conflicts;
    conflicts.sort_by_key(|(f, _)| std::cmp::Reverse(Field::rank(f)));
    for (field, marked) in conflicts {
        out.put_lines(&field, marked);
    }
    if clean {
        out.put_in_shape();
    }
    if clean && yaml::load(&out.front().join("\n")).ok()?.as_map().is_none() {
        return None;
    }
    Some(Merged {
        data: out.into_change().2,
        clean,
    })
}

/// Every field that any of these has, once.
fn fields(docs: &[&Doc]) -> Vec<String> {
    let mut seen = HashSet::new();
    let all = docs.iter().flat_map(|d| d.front().iter().filter_map(|l| field_of(l)));
    all.filter(|f| seen.insert(*f)).map(str::to_owned).collect()
}

enum Took {
    Ours,
    Theirs,
    Made(Entry),
    /// The field written so.
    Lines(Vec<String>),
    Neither,
}

/// What to take for a field. A comment that either side wrote in it has to be in what comes of it, or it's left to settle.
fn settle_field(field: &str, base: &Doc, ours: &Doc, theirs: &Doc) -> Took {
    let took = by_value(field, base, ours, theirs);
    let [was, mine, other] = [base, ours, theirs].map(|d| d.lines_of(field));
    let after = match &took {
        Took::Ours => mine.clone(),
        Took::Theirs => other.clone(),
        Took::Made(entry) => {
            let mut made = ours.clone();
            made.set(entry.clone());
            made.front().to_vec()
        }
        Took::Lines(lines) => lines.clone(),
        Took::Neither => return took,
    };
    let (was, after) = (comments_in(&was), comments_in(&after));
    let new = [&mine, &other].into_iter().flat_map(|side| comments_in(side));
    if new.filter(|c| !was.contains(c)).any(|c| !after.contains(&c)) {
        return Took::Neither;
    }
    took
}

fn by_value(field: &str, base: &Doc, ours: &Doc, theirs: &Doc) -> Took {
    let lines = [base, ours, theirs].map(|d| d.lines_of(field));
    let [was, mine, other] = &lines;
    if other == was || other == mine {
        return Took::Ours;
    }
    if mine == was {
        return Took::Theirs;
    }
    let values = [base, ours, theirs].map(|d| d.get(field).filter(|v| *v != Value::Null));
    let [was, mine, other] = &values;
    if other == was || other == mine {
        return Took::Ours;
    }
    if mine == was {
        return Took::Theirs;
    }
    let is_list = |v: &Option<Value>| v.as_ref().is_none_or(|v| v.as_strings().is_some());
    let Some(key) = Field::named(field) else {
        return Took::Neither;
    };
    if key == Field::Requires && values.iter().flatten().any(Value::has_others) {
        return requires([base, ours, theirs]).map_or(Took::Neither, Took::Lines);
    }
    // Handed to one here and another there, it isn't both of theirs.
    let is_handed = |d: &Doc| {
        let status = d.get(Field::Status.name());
        status.is_some_and(|s| s.as_str() == Some(Status::HandedOff.word()))
    };
    if key == Field::Assignees && (is_handed(ours) || is_handed(theirs)) {
        return Took::Neither;
    }
    if LISTS.contains(&key) && values.iter().all(is_list) {
        let [was, mine, other] = [base, ours, theirs].map(|d| d.list(field));
        return Entry::list(key, both(&was, mine, other)).map_or(Took::Neither, Took::Made);
    }
    let made = match key {
        Field::Estimate => estimate(was.as_ref(), mine.as_ref(), other.as_ref()).map(|p| Entry::Estimate(Some(p))),
        // Begun, or done, on the first of two days that say so.
        Field::Started | Field::Finished => {
            let date = |v: &Option<Value>| v.as_ref()?.as_str()?.parse::<jiff::civil::Date>().ok();
            date(mine)
                .zip(date(other))
                .and_then(|(a, b)| Entry::date(key, Some(a.min(b))))
        }
        _ => None,
    };
    made.map_or(Took::Neither, Took::Made)
}

/// What `requires` comes to when not all in it are ids.
fn requires(docs: [&Doc; 3]) -> Option<Vec<String>> {
    let name = Field::Requires.name();
    let [was, mine, other] = docs.map(|d| List::read(name, &d.lines_of(name)));
    let (was, mine, other) = (was?, mine?, other?);
    let ids = both(&was.texts(), mine.texts(), other.texts());
    let mut made = List::merged(&was, &mine, &other, &ids)?;
    made.spread();
    made.write()
}

/// What either side added, less what either took out, in the order of ours.
pub(crate) fn both(was: &[String], mine: Vec<String>, other: Vec<String>) -> Vec<String> {
    let has = |list: &[String], v: &String| list.contains(v);
    let added: Vec<String> = other
        .iter()
        .filter(|v| !has(was, v) && !has(&mine, v))
        .cloned()
        .collect();
    let kept = mine.into_iter().filter(|v| has(&other, v) || !has(was, v));
    kept.chain(added).collect()
}

/// The whole and what's left of it are each a number by itself.
fn estimate(was: Option<&Value>, mine: Option<&Value>, other: Option<&Value>) -> Option<Planned> {
    let (mine, other) = (mine?.as_map()?, other?.as_map()?);
    let part = |name: &str| {
        let was = was.and_then(Value::as_map).and_then(|m| m.get(name));
        match (mine.get(name), other.get(name)) {
            (a, b) if a == b || b == was => Some(a),
            (a, b) if a == was => Some(b),
            _ => None,
        }
    };
    let known = |m: &yaml::Map| m.unknown_keys(&["total", "remaining"]).is_empty();
    let (total, remaining) = (part("total")??, part("remaining")?);
    (known(mine) && known(other)).then(|| Planned {
        total: total.to_string(),
        remaining: remaining.map(Value::to_string),
    })
}

/// Each link to an item, as it's written, with the item's id.
fn links(line: &str, ids: &Ids) -> Vec<(String, String)> {
    let mut rest = line;
    let mut out = Vec::new();
    for (path, id) in ids.links(line) {
        let Some(open) = rest.find('[') else { break };
        rest = text::slice_from(rest, open);
        let Some(at) = rest.find(&path) else { break };
        let Some(close) = text::slice_from(rest, at + path.len()).find(')') else {
            break;
        };
        let end = at + path.len() + close + 1;
        out.push((id.to_string(), text::slice_to(rest, end).to_owned()));
        rest = text::slice_from(rest, end);
    }
    out
}

// -- text -------------------------------------------------------------------------------------------

/// Lines of the base that one side gave up, and those it has instead.
#[derive(Debug, Clone)]
struct Hunk {
    old: Range<usize>,
    new: Range<usize>,
    /// Items of a list, each changed where it stands. Two people who tick two boxes changed two things,
    /// though the lines touch.
    each: bool,
}

/// A hostile file could take for ever to compare as well as can be: after this, as well as it was by then.
const LONG: Duration = Duration::from_secs(2);

fn hunks(base: &[&str], side: &[&str]) -> Vec<Hunk> {
    let mut out = Vec::new();
    for op in capture_diff_slices_deadline(Algorithm::Myers, base, side, Some(Instant::now() + LONG)) {
        let (old, new) = (op.old_range(), op.new_range());
        if op.tag() == DiffTag::Equal {
            continue;
        }
        let of = |lines: &[&str], range: &Range<usize>| {
            lines
                .get(range.clone())
                .unwrap_or_default()
                .iter()
                .all(|l| is_list_item(l))
        };
        if op.tag() == DiffTag::Replace && old.len() == new.len() && of(base, &old) && of(side, &new) {
            out.extend(old.zip(new).map(|(o, n)| Hunk {
                old: o..o + 1,
                new: n..n + 1,
                each: true,
            }));
        } else {
            out.push(Hunk { old, new, each: false });
        }
    }
    out
}

fn is_list_item(line: &str) -> bool {
    let line = line.trim_start();
    let after = line.strip_prefix(['-', '*', '+']).or_else(|| {
        line.trim_start_matches(|c: char| c.is_ascii_digit())
            .strip_prefix(['.', ')'])
    });
    after.is_some_and(|rest| rest.starts_with(' '))
}

/// Text merged from two versions of it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct MergedText {
    pub text: String,
    /// Whether every change went in without a conflict, so that the text has no markers.
    pub clean: bool,
}

pub(crate) fn merge_text(base: &str, ours: &str, theirs: &str, marks: &Marks<'_>) -> MergedText {
    let [base, ours, theirs] = [base, ours, theirs].map(|t| t.split('\n').collect::<Vec<&str>>());
    let (mine, other) = (hunks(&base, &ours), hunks(&base, &theirs));
    let (mut mine, mut other) = (mine.as_slice(), other.as_slice());
    let mut out: Vec<String> = Vec::new();
    let mut clean = true;
    let mut at = 0;
    let keep = |out: &mut Vec<String>, range: Range<usize>| {
        out.extend(base.get(range).unwrap_or_default().iter().map(|l| (*l).to_owned()))
    };
    // What's next, and all that it touches on either side.
    while let Some(first) = [mine.first(), other.first()]
        .into_iter()
        .flatten()
        .min_by_key(|h| (h.old.start, h.old.end))
    {
        let (mut range, mut each) = (first.old.clone(), first.each);
        let (mut a, mut b) = (0, 0);
        loop {
            let before = (a, b);
            for (side, n) in [(mine, &mut a), (other, &mut b)] {
                while let Some(h) = side.get(*n) {
                    let apart = h.old.start > range.end || h.old.start == range.end && each && h.each;
                    if apart {
                        break;
                    }
                    range.end = range.end.max(h.old.end);
                    each &= h.each;
                    *n += 1;
                }
            }
            if before == (a, b) {
                break;
            }
        }
        keep(&mut out, at..range.start);
        at = range.end;
        let (ours_now, theirs_now) = (mine.get(..a).unwrap_or_default(), other.get(..b).unwrap_or_default());
        mine = mine.get(a..).unwrap_or_default();
        other = other.get(b..).unwrap_or_default();
        let was = base.get(range.clone()).unwrap_or_default();
        let x = changed(&base, &ours, ours_now, &range);
        let y = changed(&base, &theirs, theirs_now, &range);
        if y == was || x == y {
            out.extend(x);
        } else if x == was {
            out.extend(y);
        } else {
            let added = was.iter().all(|l| l.trim().is_empty());
            match added.then(|| one_after_the_other(&out, &x, &y)).flatten() {
                Some(lines) => out.extend(lines),
                None => {
                    clean = false;
                    out.extend(marks_at_the_difference(x, y, marks));
                }
            }
        }
    }
    keep(&mut out, at..base.len());
    MergedText {
        text: out.join("\n"),
        clean,
    }
}

/// A side's lines in the place of these of the base's.
fn changed(base: &[&str], side: &[&str], hunks: &[Hunk], range: &Range<usize>) -> Vec<String> {
    let mut out = Vec::new();
    let mut at = range.start;
    for h in hunks {
        out.extend_from_slice(base.get(at..h.old.start).unwrap_or_default());
        out.extend_from_slice(side.get(h.new.clone()).unwrap_or_default());
        at = h.old.end;
    }
    out.extend_from_slice(base.get(at..range.end).unwrap_or_default());
    out.into_iter().map(str::to_owned).collect()
}

fn heading(line: &str) -> Option<&str> {
    line.starts_with("# ")
        .then_some(line)
        .or_else(|| line.strip_prefix("## "))
        .map(str::trim_end)
}

/// What both sides added in one place, ours first: two notes are both meant. Not if there can only be one of
/// what they added: a decision's outcome, or a section.
fn one_after_the_other(before: &[String], ours: &[String], theirs: &[String]) -> Option<Vec<String>> {
    let shared = ours.iter().zip(theirs).take_while(|(a, b)| a == b).count();
    // Both made the same section.
    let shared = if ours.iter().take(shared).any(|l| heading(l).is_some()) {
        shared
    } else {
        0
    };
    let (first, ours) = ours.split_at_checked(shared)?;
    let theirs = theirs.get(shared..)?;
    let headings = |lines: &[String]| {
        lines
            .iter()
            .filter_map(|l| heading(l))
            .map(str::to_owned)
            .collect::<BTreeSet<String>>()
    };
    let (mine, other) = (headings(ours), headings(theirs));
    let under = before.iter().chain(first).rev().find_map(|l| heading(l));
    let one = |s: &str| s == "Outcome";
    let starts_under = |lines: &[String]| {
        lines
            .iter()
            .find(|l| !l.trim().is_empty())
            .is_some_and(|l| heading(l).is_none())
    };
    if !mine.is_disjoint(&other) || under.is_some_and(one) && (starts_under(ours) || starts_under(theirs)) {
        return None;
    }
    let has = |long: &[String], short: &[String]| long.starts_with(short) || long.ends_with(short);
    let mut out = first.to_vec();
    if has(theirs, ours) {
        out.extend_from_slice(theirs);
    } else if has(ours, theirs) {
        out.extend_from_slice(ours);
    } else {
        out.extend_from_slice(ours);
        // Two paragraphs with nothing between them would be one.
        if let (Some(a), Some(b)) = (ours.last(), theirs.first())
            && !a.trim().is_empty()
            && !b.trim().is_empty()
            && !(is_list_item(a) && is_list_item(b))
        {
            out.push(String::new());
        }
        out.extend_from_slice(theirs);
    }
    Some(out)
}

/// Both versions, marked, without the lines they begin and end alike.
fn marks_at_the_difference(mut ours: Vec<String>, mut theirs: Vec<String>, marks: &Marks<'_>) -> Vec<String> {
    let same = ours.iter().zip(&theirs).take_while(|(a, b)| a == b).count();
    let mut out: Vec<String> = ours.drain(..same).collect();
    theirs.drain(..same);
    let same = ours
        .iter()
        .rev()
        .zip(theirs.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let end = ours.split_off(ours.len() - same);
    theirs.truncate(theirs.len() - same);
    out.extend(marks.around(ours, theirs));
    out.extend(end);
    out
}
