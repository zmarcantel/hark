//! What `ip`, `i(`, and `i"` take in, and `ap`, `a(`, and `a"`. As with words, the exceptions are vim's.

use super::{At, Reach, Typed, after, before, first_letter, is_blank, line_of};

/// From one place to another, and how much of the last.
pub type Object = (At, At, Reach);

/// `ip` and `ap`: lines with something in them, or lines without. In visual mode over several lines already, that
/// much more; and in one that's all chosen, if it's lines that are.
pub fn paragraph(t: &Typed, mark: Option<At>, whole: bool, many: usize, around: bool) -> Option<Object> {
    let last = t.lines.len().saturating_sub(1);
    let blank = |line: usize| line_of(t, line).chars().all(is_blank);
    let here = t.at.line;
    if let Some(mark) = mark.filter(|m| m.line != here) {
        return Some(more_paragraphs(t, mark, many, around));
    }
    let in_blank = blank(here);
    let mut first = here;
    while first > 0 && blank(first - 1) == in_blank {
        first -= 1;
    }
    // The line after the last taken in so far.
    let mut end = first;
    while end <= last && blank(end) {
        end += 1;
    }
    let past = |mut end: usize, wanted: bool| {
        while end <= last && blank(end) == wanted {
            end += 1;
        }
        end
    };
    let mut left = many - usize::from(!around && in_blank);
    while left > 0 {
        left -= 1;
        if end > last {
            return None;
        }
        let blanks = !around && blank(end);
        if !blanks {
            end = past(end, false);
        }
        if left == 0 && in_blank && around {
            break;
        }
        if around || blanks {
            end = past(end, true);
        }
    }
    // With no blank lines after them, those before.
    if around && !in_blank && !blank(end - 1) {
        while first > 0 && blank(first - 1) {
            first -= 1;
        }
    }
    let end = end - 1;
    if let Some(mark) = mark
        && whole
        && first == here
    {
        return Some(more_paragraphs(t, mark, many, around));
    }
    let start = mark.filter(|m| m.line == first).unwrap_or(At { line: first, byte: 0 });
    Some((start, At { line: end, byte: 0 }, Reach::Lines))
}

/// As many more as there are. What's chosen stays characters, or lines.
fn more_paragraphs(t: &Typed, mark: At, many: usize, around: bool) -> Object {
    let blank = |line: usize| line_of(t, line).chars().all(is_blank);
    let up = t.at.line < mark.line;
    let edge = if up { 0 } else { t.lines.len().saturating_sub(1) };
    let step = |line: usize| if up { line - 1 } else { line + 1 };
    let mut line = t.at.line;
    for _ in 0..many {
        for _ in 0..if around { 2 } else { 1 } {
            if line == edge {
                break;
            }
            line = step(line);
            let kind = blank(line);
            while line != edge && blank(step(line)) == kind {
                line = step(line);
            }
        }
    }
    (mark, At { line, byte: 0 }, Reach::With)
}

/// The bracket that opens what a place is in, over any pairs between.
fn opening(t: &Typed, from: At, open: char, close: char) -> Option<At> {
    let mut deep = 0_usize;
    for line in (0..=from.line).rev() {
        let text = line_of(t, line);
        let end = if line == from.line { from.byte } else { text.len() };
        for (byte, which) in text.get(..end)?.rmatch_indices([open, close]) {
            if which.starts_with(close) {
                deep += 1;
            } else if deep == 0 {
                return Some(At { line, byte });
            } else {
                deep -= 1;
            }
        }
    }
    None
}

/// The next bracket like `wanted`, over any pairs that `other` begins; and if asked, over those in quotes: where a line has as many as make pairs,
/// or around a bracket alone, as `'('`.
fn next(t: &Typed, from: At, other: char, wanted: char, over_quotes: bool) -> Option<At> {
    let mut deep = 0_usize;
    for line in from.line..t.lines.len() {
        let text = line_of(t, line);
        let is_char = |byte: usize, around: &str| {
            byte > 0
                && text
                    .get(byte - 1..byte + 2)
                    .is_some_and(|s| s.starts_with(around) && s.ends_with(around))
        };
        let quotes: Vec<usize> = text
            .match_indices('"')
            .map(|(byte, _)| byte)
            .filter(|byte| is_bare(text, *byte) && !is_char(*byte, "'"))
            .collect();
        let paired = over_quotes && quotes.len().is_multiple_of(2);
        let start = if line == from.line { from.byte + 1 } else { 0 };
        // From within quotes, they're told from there on, and so the wrong way around, as in vim.
        let first = quotes.partition_point(|q| *q < start);
        for (byte, which) in text.match_indices([other, wanted]).filter(|(byte, _)| *byte >= start) {
            let before = quotes.partition_point(|q| *q < byte);
            let quoted = paired && (before - first) % 2 == 1;
            if quoted || (over_quotes && byte > start && is_char(byte, "'")) {
                continue;
            }
            if which.starts_with(other) {
                deep += 1;
            } else if deep == 0 {
                return Some(At { line, byte });
            } else {
                deep -= 1;
            }
        }
    }
    None
}

/// Whether there's no backslash before a character that would make it only a character.
fn is_bare(line: &str, byte: usize) -> bool {
    let before = line.get(..byte).unwrap_or_default();
    (before.len() - before.trim_end_matches('\\').len()).is_multiple_of(2)
}

/// `i(` and `a(`, and the same for the other brackets.
pub fn block(t: &Typed, mark: Option<At>, many: usize, around: bool, (open, close): (char, char)) -> Option<Object> {
    let at_open = |at: At| line_of(t, at.line).get(at.byte..).is_some_and(|r| r.starts_with(open));
    let chosen = mark;
    let mark = mark.filter(|m| *m != t.at);
    let mut from = mark.map_or(t.at, |m| m.min(t.at));
    if mark.is_none() {
        // From an indent, as from what it's before.
        if open == '{' {
            from = from.max(first_letter(t, from.line));
        }
        if at_open(from) {
            from.byte += 1;
        }
    }
    let out = |from: At| opening(t, from, open, close);
    // In none, it's the next one.
    let in_one = out(from).is_some();
    let mut start = from;
    for _ in 0..many {
        start = if in_one {
            out(start)?
        } else {
            next(t, start, close, open, false)?
        };
    }
    let mut end = next(t, start, open, close, true)?;
    if around {
        return Some((start, end, Reach::With));
    }
    loop {
        let (first, last, whole) = inside(t, start, end);
        let Some(mark) = chosen else {
            let after_last = At {
                line: last.line + 1,
                byte: 0,
            };
            return Some(match whole {
                true if first < after_last => (first, after_last, Reach::Before),
                false if first <= last => (first, last, Reach::With),
                _ => (first, first, Reach::Before),
            });
        };
        if first == end {
            return None;
        }
        if first < mark.min(t.at) || last > mark.max(t.at) || first == last {
            let last = if whole { after(t, last) } else { last };
            return Some((first, last, Reach::With));
        }
        // No more than was chosen already: the next one out.
        let from = mark.min(t.at);
        let from = match (from.byte, from.line) {
            (0, 0) => return None,
            (0, line) => {
                let byte = line_of(t, line - 1).len();
                before(t, At { line: line - 1, byte })
            }
            _ => before(t, from),
        };
        let out = opening(t, from, open, close)?;
        if out == start {
            return None;
        }
        start = out;
        end = next(t, start, open, close, true)?;
    }
}

/// The first and last of what's between two brackets: with nothing there, the last comes before the first. Where
/// the closing one is the first in its line, that's up to the end of the line before, and all of that line.
fn inside(t: &Typed, open: At, close: At) -> (At, At, bool) {
    let mut first = after(t, open);
    if first.byte == line_of(t, first.line).len() && first.line < close.line {
        first = At {
            line: first.line + 1,
            byte: 0,
        };
    }
    if close.byte > first_letter(t, close.line).byte || close.line == open.line {
        return (first, before(t, close), false);
    }
    // Lines of blanks before it go with its indent.
    let is_indent = |line: usize| {
        let text = line_of(t, line);
        !text.is_empty() && text.chars().all(is_blank)
    };
    let mut line = close.line - 1;
    while line > open.line && is_indent(line) {
        line -= 1;
    }
    let byte = line_of(t, line).len();
    (first, before(t, At { line, byte }), true)
}

/// `i"` and `a"`, and the same for the other quotes: in one line, and not at a quote with a backslash before it.
/// With more than one, with the quotes.
pub fn quoted(t: &Typed, many: usize, around: bool, quote: char) -> Option<Object> {
    let line = line_of(t, t.at.line);
    let places: Vec<usize> = line.match_indices(quote).map(|(byte, _)| byte).collect();
    let bare = |byte: &usize| is_bare(line, *byte);
    let next = |from: usize| places.iter().copied().find(|b| *b >= from);
    let closing = |open: usize| places.iter().copied().filter(bare).find(|b| *b > open);
    let here = t.at.byte;
    let (mut open, mut close);
    if places.contains(&here) {
        // It opens or it closes: only from the start of the line can that be told.
        open = next(0)?;
        close = closing(open)?;
        while close < here {
            open = next(close + 1)?;
            close = closing(open)?;
        }
    } else {
        open = places
            .iter()
            .copied()
            .filter(bare)
            .rfind(|b| *b < here)
            .or_else(|| next(here))?;
        close = closing(open)?;
    }
    let at = |byte: usize| At { byte, ..t.at };
    if around {
        let rest = line.get(close + 1..).unwrap_or_default();
        let blanks = rest.len() - rest.trim_start_matches(is_blank).len();
        close += blanks;
        if blanks == 0 {
            open = line.get(..open).unwrap_or_default().trim_end_matches(is_blank).len();
        }
    } else if many < 2 {
        return Some(match (open + 1 < close, t.mark.is_some()) {
            (true, _) => (at(open + 1), before(t, at(close)), Reach::With),
            // With nothing between, both are chosen.
            (false, true) => (at(close), at(open), Reach::With),
            (false, false) => (at(close), at(close), Reach::Before),
        });
    }
    Some((at(open), at(close), Reach::With))
}
