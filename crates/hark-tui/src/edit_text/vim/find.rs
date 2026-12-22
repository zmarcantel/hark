//! Finding: a letter in a line, as `f` and `t` do, and text anywhere, as `/` and `*` do.
//!
//! What's searched for is plain text, and so is what `:s` puts another in place of: `.`, `*`, `\`, and the rest
//! of what makes a pattern in vim are only characters here.

use unicode_segmentation::UnicodeSegmentation;

use super::{At, Class, Typed, line_of};

/// What `f`, `F`, `t`, or `T` last looked for, which `;` and `,` look for again.
#[derive(Debug, Clone, Copy)]
pub struct Letter {
    pub letter: char,
    pub forward: bool,
    /// Stop beside it, not on it.
    pub till: bool,
}

impl Letter {
    /// The place of the `many`th one in the cursor's line. `again`: from beside one, go on to the next.
    pub fn find(self, t: &Typed, many: usize, again: bool) -> Option<At> {
        let line = line_of(t, t.at.line);
        let places: Vec<(usize, &str)> = line.grapheme_indices(true).collect();
        let here = places.partition_point(|(byte, _)| *byte < t.at.byte);
        let is_it = |n: &usize| {
            places
                .get(*n)
                .is_some_and(|(_, g)| g.chars().eq(std::iter::once(self.letter)))
        };
        let passes = usize::from(again && self.till && many == 1);
        let found = if self.forward {
            (here + 1 + passes..places.len()).filter(is_it).nth(many - 1)?
        } else {
            (0..here.saturating_sub(passes)).rev().filter(is_it).nth(many - 1)?
        };
        let to = match (self.till, self.forward) {
            (false, _) => found,
            (true, true) => found - 1,
            (true, false) => found + 1,
        };
        Some(At {
            byte: places.get(to)?.0,
            ..t.at
        })
    }
}

/// What was last searched for, which `n` and `N` search for again.
#[derive(Debug, Clone)]
pub struct Sought {
    pub text: String,
    /// Only where it's a word of its own, as `*` has it.
    pub whole: bool,
    pub forward: bool,
}

impl Sought {
    /// Where it is in a line, none of them over another.
    fn in_line<'l>(&'l self, line: &'l str) -> impl Iterator<Item = usize> + 'l {
        let ends = |byte: usize| {
            let class = |c: Option<char>| c.map_or(Class::Blank, Class::of);
            let (before, after) = line.split_at_checked(byte).unwrap_or_default();
            class(before.chars().next_back()) != class(after.chars().next())
        };
        line.match_indices(&self.text)
            .map(|(byte, _)| byte)
            .filter(move |byte| !self.whole || (ends(*byte) && ends(byte + self.text.len())))
    }

    /// The `many`th from the cursor on, or back, and around from one end of the text to the other.
    pub fn find(&self, t: &Typed, forward: bool, many: usize) -> Option<At> {
        if self.text.is_empty() {
            return None;
        }
        let places: Vec<At> = t
            .lines
            .iter()
            .enumerate()
            .flat_map(|(line, l)| self.in_line(l).map(move |byte| At { line, byte }))
            .collect();
        let all = places.len();
        let more = (many - 1).checked_rem(all)?;
        let n = if forward {
            places.partition_point(|p| *p <= t.at) + more
        } else {
            places.partition_point(|p| *p < t.at) + all - 1 - more
        };
        places.get(n % all).copied()
    }
}

/// The word that `*` looks for: the one the cursor's on, or the next in its line, or else what's there that isn't
/// a word. With where it starts, and whether it's a word.
pub fn word_here(t: &Typed) -> Option<(At, String, bool)> {
    let line = line_of(t, t.at.line);
    let places: Vec<(usize, Class)> = line.char_indices().map(|(n, c)| (n, Class::of(c))).collect();
    let here = places.iter().position(|(byte, _)| *byte >= t.at.byte)?;
    let is_word = |class: Class| !matches!(class, Class::Blank | Class::Punctuation);
    let next =
        |wanted: &dyn Fn(Class) -> bool| (here..places.len()).find(|n| places.get(*n).is_some_and(|p| wanted(p.1)));
    let (on, word) = match next(&is_word) {
        Some(n) => (n, true),
        None => (next(&|c| c != Class::Blank)?, false),
    };
    let class = places.get(on)?.1;
    let first = (0..on)
        .rev()
        .take_while(|n| places.get(*n).is_some_and(|p| p.1 == class))
        .last()
        .unwrap_or(on);
    let end = (on..places.len())
        .find(|n| places.get(*n).is_some_and(|p| p.1 != class))
        .and_then(|n| places.get(n))
        .map_or(line.len(), |p| p.0);
    let byte = places.get(first)?.0;
    Some((At { byte, ..t.at }, line.get(byte..end)?.to_owned(), word))
}
