//! Merging `people.yml` or `teams.yml` when two branches changed it: each person or team by itself, and of one that
//! both changed, each field. Git takes two who are each added at the end for one change that's wanted two ways.
//!
//! As with items (see `three_way`), lists are merged as the sets that they are, and where the two want different things
//! that's left with both between git's markers.

use std::collections::HashSet;

use crate::{
    change::edit::{comment_of, comments_in, is_comment},
    change::list::List,
    change::three_way::{Marks, Merged, MergedText, both, merge_text},
    format::yaml::{self, Value},
};

/// Something with a name, and the lines it's written on: an entry of the file, or a field of one.
#[derive(Debug, Clone, PartialEq)]
struct Piece {
    name: String,
    /// The comments and blank lines before it.
    above: Vec<String>,
    lines: Vec<String>,
    value: Value,
}

/// A mapping with a line for each of its keys, and what's after the last.
#[derive(Debug, Clone, Default)]
struct Pieces {
    all: Vec<Piece>,
    below: Vec<String>,
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn says_nothing(line: &str) -> bool {
    line.trim().is_empty() || is_comment(line)
}

impl Pieces {
    /// None if the lines aren't one, each key at the start of a line.
    fn read(lines: &[String]) -> Option<Pieces> {
        let Some(margin) = lines.iter().find(|l| !says_nothing(l)).map(|l| indent_of(l)) else {
            return Some(Pieces {
                all: Vec::new(),
                below: lines.to_vec(),
            });
        };
        let mut all: Vec<(Vec<String>, Vec<String>)> = Vec::new();
        let mut noted: Vec<String> = Vec::new();
        for line in lines {
            if says_nothing(line) {
                noted.push(line.clone());
                continue;
            }
            // What closes a list, or an entry of one, may be as far out as the key.
            let is_key = indent_of(line) == margin && !line.trim_start().starts_with(['-', ']', '}']);
            match all.last_mut().filter(|_| !is_key) {
                Some((_, lines)) => {
                    lines.append(&mut noted);
                    lines.push(line.clone());
                }
                None => all.push((std::mem::take(&mut noted), vec![line.clone()])),
            }
        }
        // A comment that's further in than the next key is about what's before it.
        let mut ends: Vec<Vec<String>> = all
            .iter_mut()
            .skip(1)
            .map(|(above, _)| take_deeper(above, margin))
            .collect();
        ends.push(take_deeper(&mut noted, margin));
        for ((_, lines), end) in all.iter_mut().zip(ends) {
            lines.extend(end);
        }

        let read = |(above, lines): (Vec<String>, Vec<String>)| {
            let map = yaml::load(&lines.join("\n")).ok()?;
            let mut held = map.as_map()?.iter();
            let (name, value) = held.next()?;
            held.next().is_none().then(|| Piece {
                name: name.to_string(),
                above,
                lines,
                value: value.clone(),
            })
        };
        let all: Vec<Piece> = all.into_iter().map(read).collect::<Option<_>>()?;
        let mut seen = HashSet::new();
        all.iter()
            .all(|p| seen.insert(p.name.clone()))
            .then_some(Pieces { all, below: noted })
    }

    fn get(&self, name: &str) -> Option<&Piece> {
        self.all.iter().find(|p| p.name == name)
    }
}

/// The lines at the start that are further in than this, to the last that's a comment.
fn take_deeper(lines: &mut Vec<String>, margin: usize) -> Vec<String> {
    let deeper = lines
        .iter()
        .take_while(|l| l.trim().is_empty() || indent_of(l) > margin);
    let deeper: Vec<bool> = deeper.map(|l| is_comment(l)).collect();
    let many = deeper.iter().rposition(|is| *is).map_or(0, |n| n + 1);
    lines.drain(..many).collect()
}

/// Merge two versions of a file of entries, `base` being what both were made from: empty if each was made anew. None if
/// one of them can't be read as one, so that only its lines can be merged.
pub fn merge(base: &[u8], ours: &[u8], theirs: &[u8], marks: &Marks<'_>) -> Option<Merged> {
    let read = |data: &[u8]| {
        let text = std::str::from_utf8(data).ok()?;
        // An item starts so, and isn't one of these.
        if text.starts_with("---") || text.contains('\r') {
            return None;
        }
        let lines: Vec<String> = text.lines().map(str::to_owned).collect();
        let pieces = Pieces::read(&lines)?;
        let is_entry = |v: &Value| matches!(v, Value::Map(_) | Value::Null);
        pieces.all.iter().all(|p| is_entry(&p.value)).then_some(pieces)
    };
    let (base, ours, theirs) = (read(base)?, read(ours)?, read(theirs)?);
    let mut merging = Merging { marks, clean: true };
    let lines = merging.pieces(&base, &ours, &theirs, 0);
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    if merging.clean && Pieces::read(&lines).is_none() {
        return None;
    }
    Some(Merged {
        data: text.into_bytes(),
        clean: merging.clean,
    })
}

struct Merging<'m> {
    marks: &'m Marks<'m>,
    clean: bool,
}

impl Merging<'_> {
    fn marked(&mut self, ours: &[String], theirs: &[String]) -> Vec<String> {
        self.clean = false;
        self.marks.around(ours.to_vec(), theirs.to_vec())
    }

    /// Comments and blank lines, by what each side did to them.
    fn between(&mut self, base: &[String], ours: &[String], theirs: &[String]) -> Vec<String> {
        if theirs == base || theirs == ours {
            return ours.to_vec();
        }
        if ours == base {
            return theirs.to_vec();
        }
        let text = |lines: &[String]| lines.iter().map(|l| format!("{l}\n")).collect::<String>();
        let MergedText { text, clean } = merge_text(&text(base), &text(ours), &text(theirs), self.marks);
        self.clean &= clean;
        text.lines().map(str::to_owned).collect()
    }

    /// `depth`: 0 for the entries of the file, 1 for the fields of one, and so on.
    fn pieces(&mut self, base: &Pieces, ours: &Pieces, theirs: &Pieces, depth: usize) -> Vec<String> {
        // In our order, with each that's only theirs after the one it follows there.
        let mut names: Vec<&str> = ours.all.iter().map(|p| p.name.as_str()).collect();
        let mut before: Option<&str> = None;
        for piece in &theirs.all {
            if !names.contains(&piece.name.as_str()) {
                let after = before.and_then(|b| names.iter().position(|n| *n == b));
                // At the end, ours goes first, as it does wherever both added something.
                let ours_too = |n: &&&str| base.get(n).is_none() && theirs.get(n).is_none();
                let at = after.map_or(0, |n| n + 1);
                let at = at + names.iter().skip(at).take_while(ours_too).count();
                names.insert(at, &piece.name);
            }
            before = Some(&piece.name);
        }

        let mut out = Vec::new();
        for name in names {
            let [was, mine, other] = [base, ours, theirs].map(|side| side.get(name));
            match (was, mine, other) {
                (_, Some(mine), Some(other)) => {
                    let above = was.map(|w| w.above.as_slice()).unwrap_or_default();
                    out.extend(self.between(above, &mine.above, &other.above));
                    out.extend(self.one(was, mine, other, depth));
                }
                (None, Some(new), None) => out.extend(new.above.iter().chain(&new.lines).cloned()),
                (None, None, Some(new)) => {
                    // The same heading over the first of each, where each side made the file.
                    let is_there = ours.all.iter().any(|p| p.above == new.above);
                    let above = new.above.iter().filter(|l| !is_there || l.trim().is_empty());
                    out.extend(above.chain(&new.lines).cloned());
                }
                // One took it out, and that's what's wanted unless the other changed it.
                (Some(was), mine, other) if mine.or(other).is_some_and(|kept| kept.lines != was.lines) => {
                    let Some(kept) = mine.or(other) else { continue };
                    // A list with nobody left in it isn't written at all.
                    let less = (depth > 0).then(|| emptied(was, kept)).flatten();
                    if less.as_ref().is_none_or(|lines| !lines.is_empty()) {
                        out.extend(kept.above.iter().cloned());
                    }
                    let lines = |side: Option<&Piece>| side.map(|p| p.lines.clone()).unwrap_or_default();
                    out.extend(less.unwrap_or_else(|| self.marked(&lines(mine), &lines(other))));
                }
                _ => {}
            }
        }
        out.extend(self.between(&base.below, &ours.below, &theirs.below));
        out
    }

    /// What two sides that both have something made of it.
    fn one(&mut self, was: Option<&Piece>, mine: &Piece, other: &Piece, depth: usize) -> Vec<String> {
        let before = was.map(|w| w.lines.as_slice()).unwrap_or_default();
        if other.lines == before || other.lines == mine.lines {
            return mine.lines.clone();
        }
        if mine.lines == before {
            return other.lines.clone();
        }
        let had = self.clean;
        let made = self.by_value(was, mine, other, depth);
        // A comment that either side wrote is in what comes of it, or it's left to settle.
        let new = [mine, other].into_iter().flat_map(|side| comments_in(&side.lines));
        let mut new = new.filter(|c| !comments_in(before).contains(c));
        if let Some(made) = made.filter(|made| new.all(|c| comments_in(made).contains(&c))) {
            return made;
        }
        self.clean = had;
        self.marked(&mine.lines, &other.lines)
    }

    fn by_value(&mut self, was: Option<&Piece>, mine: &Piece, other: &Piece, depth: usize) -> Option<Vec<String>> {
        let before = was.map(|w| &w.value).filter(|v| **v != Value::Null);
        if other.value == mine.value || Some(&other.value) == before {
            return Some(mine.lines.clone());
        }
        if Some(&mine.value) == before {
            return Some(other.lines.clone());
        }
        let is_list = |v: &Value| matches!(v, Value::List(_) | Value::Null);
        if depth > 0 && is_list(&mine.value) && is_list(&other.value) && before.is_none_or(is_list) {
            return lists(was, mine, other);
        }
        // Each key on a line of its own, in all of them.
        let under = |piece: Option<&Piece>| -> Option<(String, Pieces)> {
            let Some(piece) = piece else {
                return Some((String::new(), Pieces::default()));
            };
            let (head, rest) = piece.lines.split_first()?;
            let opens = head.strip_suffix(comment_of(head))?.trim_end().ends_with(':');
            let pieces = Pieces::read(rest)?;
            (opens && matches!(piece.value, Value::Map(_) | Value::Null)).then(|| (head.clone(), pieces))
        };
        let margin = |p: &Pieces| p.all.first().and_then(|p| p.lines.first()).map(|l| indent_of(l));
        if let (Some((was_head, base)), Some((head, ours)), Some((their_head, mut theirs))) =
            (under(was), under(Some(mine)), under(Some(other)))
        {
            // As deep as ours.
            if let (Some(to), Some(from)) = (margin(&ours), margin(&theirs))
                && to != from
            {
                let lines = other.lines.iter().skip(1).map(|l| {
                    let rest = l.strip_prefix(&" ".repeat(from.min(indent_of(l)))).unwrap_or(l);
                    if rest.is_empty() {
                        String::new()
                    } else {
                        format!("{}{rest}", " ".repeat(to))
                    }
                });
                theirs = Pieces::read(&lines.collect::<Vec<_>>())?;
            }
            let head = if head == was_head { their_head } else { head };
            let mut out = vec![head];
            out.extend(self.pieces(&base, &ours, &theirs, depth + 1));
            return Some(out);
        }
        in_braces(was, mine, other)
    }
}

/// What either side added to a list, less what either took out. None if it can't be told entry by entry.
fn lists(was: Option<&Piece>, mine: &Piece, other: &Piece) -> Option<Vec<String>> {
    let margin = mine.lines.first().map_or(0, |l| indent_of(l));
    let read = |piece: &Piece| {
        let depth = piece.lines.first().map_or(0, |l| indent_of(l));
        let out = |l: &String| l.get(depth.min(indent_of(l))..).unwrap_or_default().to_owned();
        List::read(&piece.name, &piece.lines.iter().map(out).collect::<Vec<_>>())
    };
    let empty = || List::read(&mine.name, &[]);
    let (before, ours, theirs) = (was.map_or_else(empty, read)?, read(mine)?, read(other)?);
    if [&before, &ours, &theirs].iter().any(|l| !l.others().is_empty()) {
        return None;
    }
    let texts = both(&before.texts(), ours.texts(), theirs.texts());
    let pad = " ".repeat(margin);
    // One that's on a line stays on it, as an email is.
    let is_short = |piece: &Piece| piece.lines.len() <= 1 && comments_in(&piece.lines).is_empty();
    if is_short(mine) && is_short(other) && !texts.is_empty() {
        let all = Value::List(texts.into_iter().map(Value::Str).collect());
        return Some(vec![format!("{pad}{}: {}", mine.name, yaml::render(&all))]);
    }
    // With what they say beside each.
    let mut made = List::merged(&before, &ours, &theirs, &texts)?;
    made.take_lines(&theirs);
    let lines = made.write()?;
    Some(
        lines
            .into_iter()
            .map(|l| if l.is_empty() { l } else { format!("{pad}{l}") })
            .collect(),
    )
}

/// A list that one side changed and the other took all out of. None if it isn't one, or that would lose a comment.
fn emptied(was: &Piece, kept: &Piece) -> Option<Vec<String>> {
    let is_list = |p: &Piece| matches!(p.value, Value::List(_));
    let none = Piece {
        above: Vec::new(),
        lines: Vec::new(),
        ..kept.clone()
    };
    let lines = (is_list(was) && is_list(kept)).then(|| lists(Some(was), kept, &none))??;
    let had = comments_in(&was.lines);
    let mut new = comments_in(&kept.lines).into_iter().filter(|c| !had.contains(c));
    new.all(|c| comments_in(&lines).contains(&c)).then_some(lines)
}

/// `{github: ana, slack: ana.r}`, each key by itself.
fn in_braces(was: Option<&Piece>, mine: &Piece, other: &Piece) -> Option<Vec<String>> {
    let [line] = mine.lines.as_slice() else { return None };
    let empty = yaml::Map::default();
    let before = was.and_then(|w| w.value.as_map()).unwrap_or(&empty);
    let (ours, theirs) = (mine.value.as_map()?, other.value.as_map()?);
    if !comments_in(&mine.lines).is_empty() {
        return None;
    }
    let names = ours.iter().chain(theirs.iter()).map(|(k, _)| k.to_string());
    let mut seen = HashSet::new();
    let mut parts = Vec::new();
    for name in names.filter(|n| seen.insert(n.clone())) {
        let [was, mine, other] = [before, ours, theirs].map(|m| m.get(&name));
        let now = match (was, mine, other) {
            (was, mine, other) if other == was || other == mine => mine,
            (was, mine, other) if mine == was => other,
            _ => return None,
        };
        parts.extend(now.map(|v| format!("{}: {}", yaml::render_str(&name, true), yaml::render(v))));
    }
    let pad = " ".repeat(indent_of(line));
    Some(vec![format!(
        "{pad}{}: {{{}}}",
        yaml::render_str(&mine.name, false),
        parts.join(", ")
    )])
}
