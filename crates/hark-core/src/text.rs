//! Small questions about text that the standard library doesn't answer, none of which can panic.

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// The part of `text` from `start` to `end`, in bytes; empty if that isn't a part of it.
pub fn slice(text: &str, start: usize, end: usize) -> &str {
    text.get(start..end).unwrap_or_default()
}

/// The part of `text` from `start` on, in bytes; empty if there's none.
pub fn slice_from(text: &str, start: usize) -> &str {
    text.get(start..).unwrap_or_default()
}

/// The part of `text` before `end`, in bytes; empty if that isn't a part of it.
pub fn slice_to(text: &str, end: usize) -> &str {
    text.get(..end).unwrap_or_default()
}

/// A letter, digit or underscore, of any script.
pub(crate) fn is_word(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

/// `1 item`, `2 items`: a count with its noun.
pub fn count(n: usize, noun: &str) -> String {
    if n == 1 {
        format!("{n} {noun}")
    } else {
        format!("{n} {noun}s")
    }
}

/// Text as a file name holds it: lowercase letters and digits, joined by hyphens, without their
/// accents: `Łódź, März` is `lodz-marz`. Empty if it has no Latin letters or digits.
pub fn slug(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut gap = false;
    let mut push = |c: char| {
        if c.is_ascii_alphanumeric() {
            if gap && !out.is_empty() {
                out.push('-');
            }
            gap = false;
            out.push(c.to_ascii_lowercase());
        } else {
            gap = true;
        }
    };
    for c in text.to_lowercase().chars() {
        // Letters that aren't a plain one with a mark on it, so Unicode has no simpler form of them.
        let plain = match c {
            'ß' => "ss",
            'æ' => "ae",
            'œ' => "oe",
            'ø' => "o",
            'ł' => "l",
            'đ' | 'ð' => "d",
            'þ' => "th",
            'ħ' => "h",
            'ı' => "i",
            'ŋ' => "n",
            _ => {
                c.nfkd().filter(|m| !is_combining_mark(*m)).for_each(&mut push);
                continue;
            }
        };
        plain.chars().for_each(&mut push);
    }
    out
}

/// Words for a shell to take as one word, as they are.
pub fn quoted(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "_./@%+=:,-".contains(c);
    if !word.is_empty() && !word.starts_with('-') && word.chars().all(plain) {
        return word.to_owned();
    }
    format!("'{}'", word.replace('\'', "'\\''"))
}

/// How many columns text takes in a terminal.
pub fn width(text: &str) -> usize {
    text.width()
}

/// Text cut to fit `columns`, with an ellipsis if any is lost.
pub fn fit(text: &str, columns: usize) -> String {
    if width(text) <= columns {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in text.chars() {
        let w = c.width().unwrap_or(0);
        if used + w + 1 > columns {
            break;
        }
        used += w;
        out.push(c);
    }
    if columns > 0 {
        out.push('…');
    }
    out
}

/// Text as lines of at most `columns`, broken between words, and within a word only if it's longer
/// than a line. Always at least one line.
pub fn wrap(text: &str, columns: usize) -> Vec<String> {
    let columns = columns.max(1);
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut used = 0;
    for word in text.split_whitespace() {
        let w = width(word);
        if used > 0 && used + 1 + w > columns {
            lines.push(std::mem::take(&mut line));
            used = 0;
        }
        if used > 0 {
            line.push(' ');
            used += 1;
        }
        for c in word.chars() {
            let cw = c.width().unwrap_or(0);
            if used + cw > columns && used > 0 {
                lines.push(std::mem::take(&mut line));
                used = 0;
            }
            line.push(c);
            used += cw;
        }
    }
    if !line.is_empty() || lines.is_empty() {
        lines.push(line);
    }
    lines
}

/// The closest of `known` to what someone typed, if any is close.
pub(crate) fn closest<'a>(typed: &str, known: &[&'a str]) -> Option<&'a str> {
    similar::get_close_matches(typed, known, 1, 0.6).first().copied()
}

/// The one of `known` that this was meant to be, if it's a single slip from it: a letter added, missing, or wrong, two
/// that changed places, or only the case.
pub(crate) fn slip_of<'a>(typed: &str, known: &[&'a str]) -> Option<&'a str> {
    known.iter().copied().find(|k| is_slip(typed, k))
}

fn is_slip(typed: &str, meant: &str) -> bool {
    let (typed, meant) = (typed.to_lowercase(), meant.to_lowercase());
    let (typed, meant): (Vec<char>, Vec<char>) = (typed.chars().collect(), meant.chars().collect());
    let same = typed.iter().zip(&meant).take_while(|(a, b)| a == b).count();
    let (typed, meant) = (typed.iter().skip(same), meant.iter().skip(same));
    let same = typed
        .clone()
        .rev()
        .zip(meant.clone().rev())
        .take_while(|(a, b)| a == b)
        .count();
    // What's left between the start and the end that they share.
    let typed: Vec<&char> = typed.rev().skip(same).collect();
    let meant: Vec<&char> = meant.rev().skip(same).collect();
    match (typed.as_slice(), meant.as_slice()) {
        ([a, b], [c, d]) => a == d && b == c,
        (typed, meant) => typed.len() <= 1 && meant.len() <= 1,
    }
}

/// `a, b, c`.
pub fn join<T: ToString>(items: impl IntoIterator<Item = T>, with: &str) -> String {
    items.into_iter().map(|i| i.to_string()).collect::<Vec<_>>().join(with)
}

/// With its first letter a capital, whatever script it's in.
pub fn capitalized(said: &str) -> String {
    let mut letters = said.chars();
    letters
        .next()
        .map(|c| c.to_uppercase().chain(letters).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_capital_is_made_of_any_first_letter() {
        assert_eq!(super::capitalized("élan vital"), "Élan vital");
        assert_eq!(super::capitalized("ß"), "SS");
        assert_eq!(super::capitalized("x"), "X");
        assert_eq!(super::capitalized(""), "");
    }

    use super::*;

    #[test]
    fn a_slip_is_one_letter_or_two_that_changed_places() {
        for typed in [
            "asignees",
            "assigneess",
            "assignees",
            "Assignees",
            "assignes",
            "assigness",
            "assginees",
        ] {
            assert_eq!(slip_of(typed, &["owner", "assignees"]), Some("assignees"), "{typed}");
        }
        for typed in ["asigness", "assigned_to", "", "teams", "seengissa"] {
            assert_eq!(slip_of(typed, &["owner", "assignees"]), None, "{typed}");
        }
    }

    /// A branch's name can hold nearly anything, and is shown in a command to copy.
    #[test]
    fn a_word_for_a_shell_is_only_a_word() {
        assert_eq!(quoted("ana/T00001-x"), "ana/T00001-x");
        assert_eq!(quoted("x;$(rm -rf ~)"), "'x;$(rm -rf ~)'");
        assert_eq!(quoted("it's"), r"'it'\''s'");
        assert_eq!(quoted("-f"), "'-f'");
        assert_eq!(quoted(""), "''");
    }

    #[test]
    fn slugs_drop_accents_and_punctuation() {
        assert_eq!(slug("Łódź, März"), "lodz-marz");
        assert_eq!(slug("№ 5: ﬁnish -- it!"), "no-5-finish-it");
        assert_eq!(slug("日本"), "");
    }

    #[test]
    fn wrapping_breaks_long_words_and_keeps_short_ones() {
        assert_eq!(wrap("one two three", 7), ["one two", "three"]);
        assert_eq!(wrap("abcdefgh ij", 3), ["abc", "def", "gh", "ij"]);
        assert_eq!(wrap("", 3), [""]);
    }

    #[test]
    fn fitting_counts_columns_not_characters() {
        assert_eq!(fit("日本語", 5), "日本…");
        assert_eq!(fit("abc", 3), "abc");
    }
}
