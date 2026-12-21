//! Finding items by words someone remembers of them, the likeliest first.
//!
//! Every word must be somewhere in an item: in its title, its labels or its body. A word finds itself, words
//! that begin with it, and its other English endings, so `retry` finds "retries" and "retrying". When that
//! finds little, words that are nearly the same are looked for too, and come after the rest: someone typing
//! a name they half remember wants what they meant, but never in front of what they said.
//!
//! `--where` is the other way to find items, and stays exact: what a command is going to change should be
//! what was asked for, not what's like it.

use std::cmp::Reverse;

use rayon::prelude::*;

use crate::{
    format::characters::folded,
    plan::{Bodies, Item, Plan, Row},
    text::{self, slice_from, slice_to},
};

/// Fewer than this, and words that are nearly the same are looked for.
const FEW: usize = 8;

/// How well a word in a text is the one that was typed.
const SAME: u32 = 100;
const ENDS_OTHERWISE: u32 = 85;
const BEGINS: u32 = 75;
const INSIDE: u32 = 35;
const ONE_SLIP: u32 = 30;
const TWO_SLIPS: u32 = 20;

/// How much more it says of an item to have a word in its title, or in a label, than in its body.
const IN_TITLE: u32 = 4;
const IN_LABEL: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub row: Row,
    /// A word in it is only nearly one that was typed.
    pub near: bool,
    score: u32,
}

/// What to look in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum In {
    Titles,
    Everything,
}

/// What was typed, as words to find.
#[derive(Debug, Clone, Default)]
pub struct Words(Vec<String>);

impl Words {
    pub fn new(typed: &str) -> Words {
        Words(words_in(&folded(typed)).map(|(_, word)| word.to_owned()).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The items that have them all, the likeliest first.
    pub fn search(&self, plan: &Plan, within: In, wanted: impl Fn(&Item) -> bool + Sync) -> Vec<Hit> {
        if self.is_empty() {
            return Vec::new();
        }
        let bodies = (within == In::Everything).then(|| plan.bodies());
        let items: Vec<&Item> = plan.items().filter(|i| wanted(i)).collect();
        let find = |near: bool, but: &[Hit]| -> Vec<Hit> {
            let looked = items.par_iter().filter(|i| but.iter().all(|h| h.row != i.row));
            let mut hits: Vec<Hit> = looked.filter_map(|i| self.hit(i, bodies, near)).collect();
            hits.sort_by_key(|h| (Reverse(h.score), h.row));
            hits
        };
        let mut hits = find(false, &[]);
        if hits.len() < FEW {
            let more = find(true, &hits);
            hits.extend(more);
        }
        hits
    }

    fn hit(&self, item: &Item, bodies: Option<Bodies<'_>>, near: bool) -> Option<Hit> {
        let title = folded(&item.title);
        let labels: Vec<String> = item.labels.iter().map(|l| folded(l)).collect();
        // Only once a word isn't in the title: most items have none of them, but a title is quick to see.
        let mut body = None;
        let mut score = 0;
        for word in &self.0 {
            let in_title = quality(word, &title, near) * IN_TITLE;
            let in_label = labels.iter().map(|l| quality(word, l, near)).max().unwrap_or(0) * IN_LABEL;
            let mut best = in_title.max(in_label);
            if best < SAME {
                let body = body.get_or_insert_with(|| bodies.map(|b| b.lower(item)).unwrap_or_default());
                best = best.max(quality(word, body, near));
            }
            if best == 0 {
                return None;
            }
            score += best;
        }
        let asked = self.0.join(" ");
        if title == asked {
            score *= 2;
        } else if self.0.len() > 1 && title.contains(&asked) {
            score += score / 2;
        }
        // Someone is likelier to look for what's still to be done.
        Some(Hit {
            row: item.row,
            near,
            score: if item.is_open() { score } else { score * 3 / 4 },
        })
    }

    /// How well a text has them all, 0 if it doesn't.
    pub fn rate(&self, said: &str, near: bool) -> u32 {
        let said = folded(said);
        let rates = self.0.iter().map(|w| quality(w, &said, near));
        rates.min().unwrap_or(0)
    }

    /// The line of an item's body that has the first word its title and labels don't: why it was found. Cut
    /// to so many columns, with the word in them.
    pub fn excerpt(&self, plan: &Plan, item: &Item, columns: usize) -> Option<String> {
        let said = folded(&format!("{} {}", item.title, item.labels.join(" ")));
        let word = self.0.iter().find(|w| quality(w, &said, false) == 0)?;
        let body = plan.body(item);
        let line = |near| {
            body.lines()
                .find(|l| !l.starts_with("# ") && quality(word, &folded(l), near) > 0)
        };
        let line = line(false).or_else(|| line(true))?.trim();
        let before = folded(line)
            .find(stem(word))
            .map_or(0, |at| slice_to(line, at).chars().count());
        let skipped = before.saturating_sub(columns / 2);
        if skipped == 0 || text::width(line) <= columns {
            return Some(text::fit(line, columns));
        }
        let rest: String = line.chars().skip(skipped).skip_while(|c| !c.is_whitespace()).collect();
        Some(text::fit(&format!("…{}", rest.trim_start()), columns))
    }
}

/// How well the best word in a text is this one, 0 if none is.
fn quality(word: &str, text: &str, near: bool) -> u32 {
    let sure = surely(word, text);
    if sure > 0 || !near {
        return sure;
    }
    let length = word.chars().count();
    let allowed = match length {
        0..4 => return 0, // nearly every short word is one letter from another
        4..8 => 1,
        _ => 2,
    };
    let first = word.chars().next();
    let alike =
        words_in(text).filter(|(_, w)| w.chars().next() == first && w.len().abs_diff(word.len()) <= 4 * allowed);
    let fewest = alike.map(|(_, w)| slips(word, w, allowed)).min();
    match fewest.filter(|n| *n <= allowed) {
        Some(0 | 1) => ONE_SLIP,
        Some(_) => TWO_SLIPS,
        None => 0,
    }
}

fn surely(word: &str, text: &str) -> u32 {
    let stem = stem(word);
    let mut best = 0;
    for (at, _) in text.match_indices(stem) {
        let starts = !slice_to(text, at).ends_with(text::is_word);
        let rest = slice_from(text, at);
        let found = slice_to(rest, rest.find(|c| !text::is_word(c)).unwrap_or(rest.len()));
        let is = match () {
            () if starts && found == word => return SAME,
            () if starts && self::stem(found) == stem => ENDS_OTHERWISE,
            () if starts && found.starts_with(word) => BEGINS,
            () if rest.starts_with(word) && word.chars().nth(2).is_some() => INSIDE,
            () if rest.starts_with(word) && !word.is_ascii() => INSIDE, // of a script with no spaces
            () => 0,
        };
        best = best.max(is);
    }
    best
}

fn words_in(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.split(|c| !text::is_word(c)).filter(|w| !w.is_empty()).enumerate()
}

/// An English word without its ending, as far as `retry`, `retries`, `retried` and `retrying` have the same.
/// Always what the word begins with, and never too little to tell words apart.
fn stem(word: &str) -> &str {
    if !word.is_ascii() || word.len() < 4 {
        return word;
    }
    let without = |ending: &str, least: usize| word.strip_suffix(ending).filter(|left| left.len() >= least);
    // Whether a letter was doubled for the ending, as in "running", but not as in "falling".
    let single = |left: &'_ str| -> usize {
        match left.as_bytes() {
            [.., a, b] if a == b && !b"aeioulsz".contains(b) => left.len() - 1,
            _ => left.len(),
        }
    };
    let left = if let Some(left) = without("ies", 3)
        .or_else(|| without("ied", 3))
        .or_else(|| without("ying", 3))
    {
        left.len()
    } else if let Some(left) = without("ing", 3)
        .or_else(|| without("ed", 3))
        .filter(|l| l.contains(['a', 'e', 'i', 'o', 'u', 'y']))
    {
        single(left)
    } else if let Some(left) = ["sses", "shes", "ches", "xes", "zes"]
        .iter()
        .find_map(|e| without(e, 1))
    {
        left.len()
            + if word.ends_with("xes") || word.ends_with("zes") {
                1
            } else {
                2
            }
    } else if let Some(left) = without("s", 3).filter(|l| !l.ends_with(['s', 'u', 'i'])) {
        left.len()
    } else {
        word.len()
    };
    let left = slice_to(word, left);
    // "cache" and "caching", "retry" and "retries".
    left.strip_suffix(['e', 'y']).filter(|l| l.len() >= 3).unwrap_or(left)
}

/// How many letters were left out, added, changed or swapped with the next between two words, if it's no
/// more than `most`; or else something above that.
fn slips(a: &str, b: &str, most: usize) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len().abs_diff(b.len()) > most {
        return most + 1;
    }
    let mut above: Vec<usize> = Vec::new();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    let get = |row: &[usize], at: usize| row.get(at).copied().unwrap_or(usize::MAX / 2);
    for (i, x) in a.iter().enumerate() {
        let mut next = vec![i + 1];
        for (j, y) in b.iter().enumerate() {
            let mut least = (get(&row, j) + usize::from(x != y))
                .min(get(&row, j + 1) + 1)
                .min(get(&next, j) + 1);
            let swapped = i > 0 && j > 0 && a.get(i - 1) == Some(y) && b.get(j - 1) == Some(x);
            if swapped {
                least = least.min(get(&above, j - 1) + 1);
            }
            next.push(least);
        }
        if next.iter().min().is_some_and(|least| *least > most) {
            return most + 1;
        }
        above = std::mem::replace(&mut row, next);
    }
    get(&row, b.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_endings_are_one_word() {
        for words in [
            &["retry", "retries", "retried", "retrying"][..],
            &["cache", "caches", "cached", "caching"],
            &["run", "runs", "running"],
            &["fix", "fixes", "fixed", "fixing"],
            &["match", "matches", "matching"],
            &["class", "classes"],
            &["call", "calls", "called", "calling"],
        ] {
            let stems: Vec<&str> = words.iter().map(|w| stem(w)).collect();
            assert!(stems.windows(2).all(|s| s.first() == s.last()), "{words:?}: {stems:?}");
        }
        for (one, other) in [
            ("string", "stred"),
            ("status", "state"),
            ("need", "ne"),
            ("thing", "the"),
            ("process", "proc"),
        ] {
            assert_ne!(stem(one), stem(other), "{one} {other}");
        }
    }

    #[test]
    fn slips_are_counted_to_a_limit() {
        for (a, b, n) in [
            ("search", "search", 0),
            ("serach", "search", 1),
            ("seach", "search", 1),
            ("searxh", "search", 1),
            ("reconsile", "reconcile", 1),
            ("recnocil", "reconcile", 2),
        ] {
            assert_eq!(slips(a, b, 2), n, "{a} {b}");
        }
        assert!(slips("parser", "search", 1) > 1);
    }

    #[test]
    fn the_better_the_word_the_higher_it_is() {
        let of = |text: &str| quality("retry", text, true);
        let all = [
            "a retry b",
            "it retries",
            "a retryable b",
            "an xretry",
            "a rerty b",
            "nothing",
        ]
        .map(of);
        assert!(all.windows(2).all(|w| w.first() > w.last()), "{all:?}");
        assert_eq!(quality("io", "audio", false), 0);
        assert_eq!(quality("検索", "全文検索を直す", false), INSIDE);
    }
}
