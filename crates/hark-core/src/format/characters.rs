//! Which characters may be where.
//!
//! - **Titles, labels and names** are to be read, searched and typed. They're letters of any script, digits
//!   and punctuation on one line, with no emoji. Nothing in them may be invisible or turn the text around
//!   it, since two that look the same would then be different, or one would say what it doesn't.
//! - **Bodies** hold anything that UTF-8 does, but control characters. What's invisible there is shown as �.
//! - **File names and handles** are ASCII, for the sake of every file system and keyboard.
//!
//! Letters that can be written in two ways, as é can, are the same letter: titles and labels are kept in
//! the shorter one, and searches take either.

use std::borrow::Cow;

use unicode_normalization::{IsNormalized, UnicodeNormalization, char::is_combining_mark, is_nfc_quick};

use crate::text;

/// What a terminal acts on rather than shows.
pub fn is_control(c: char) -> bool {
    c.is_control()
}

/// What shows as nothing at all, or changes the direction of what's around it: all that Unicode calls
/// Default_Ignorable_Code_Point, line and paragraph ends, what marks notes between lines, and the blank of braille.
fn is_invisible(c: char) -> bool {
    matches!(u32::from(c),
        0xAD | 0x34F | 0x61C | 0x115F | 0x1160 | 0x17B4 | 0x17B5 | 0x180B..=0x180F | 0x200B..=0x200F
        | 0x2028..=0x202E | 0x2060..=0x206F | 0x2800 | 0x3164 | 0xFE00..=0xFE0F | 0xFEFF | 0xFFA0 | 0xFFF0..=0xFFFB
        | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0000..=0xE0FFF)
}

/// Whether a character that picks another look for the one before it, such as a colour emoji or the form of a
/// Chinese character in a name, has one to pick for. Anywhere else it's only a way to hide something.
fn picks(selector: char, before: char) -> bool {
    let of = u32::from(before);
    let han = matches!(of, 0x3005..=0x3007 | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x3FFFF);
    match u32::from(selector) {
        // As text, or in colour: signs that came before emoji, and the digits of keycaps.
        0xFE0E | 0xFE0F => {
            is_emoji(before) && before != '\u{FE0F}'
                || matches!(of, 0x23 | 0x2A | 0x30..=0x39 | 0xA9 | 0xAE | 0x2030..=0x2BFF | 0x3030 | 0x303D | 0x3297 | 0x3299)
                    && !is_invisible(before)
        }
        0xFE00..=0xFE02 => {
            han || matches!(of, 0x2200..=0x22FF | 0x2A00..=0x2AFF | 0x3001 | 0x3002 | 0xFF01 | 0xFF0C | 0xFF0E)
        }
        0xE0100..=0xE01EF => han,
        0x180B..=0x180D | 0x180F => matches!(of, 0x1820..=0x18AA),
        _ => false,
    }
}

/// The scripts whose letters change shape beside each other, where words are written with a joiner or a
/// non-joiner in them: from Arabic to Mongolian.
fn joins(c: char) -> bool {
    matches!(u32::from(c), 0x600..=0x109F | 0x1700..=0x1CFF | 0xA800..=0xABFF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFC | 0x10A00..=0x11FFF)
        && (c.is_alphabetic() || is_combining_mark(c))
}

/// Whether this is an emoji, as people would call it: not an arrow, ©, or a plain ✓.
pub(crate) fn is_emoji(c: char) -> bool {
    matches!(u32::from(c),
        0x20E3 | 0x231A | 0x231B | 0x2328 | 0x23CF | 0x23E9..=0x23F3 | 0x23F8..=0x23FA | 0x25FD | 0x25FE
        | 0x2600..=0x2604 | 0x260E | 0x2611 | 0x2614 | 0x2615 | 0x2618 | 0x261D | 0x2620 | 0x2622 | 0x2623 | 0x2626 | 0x262A
        | 0x262E | 0x262F | 0x2638..=0x263A | 0x2640 | 0x2642 | 0x2648..=0x2653 | 0x265F | 0x2660 | 0x2663 | 0x2665 | 0x2666
        | 0x2668 | 0x267B | 0x267E | 0x267F | 0x2692..=0x2697 | 0x2699 | 0x269B | 0x269C | 0x26A0 | 0x26A1 | 0x26A7 | 0x26AA
        | 0x26AB | 0x26B0 | 0x26B1 | 0x26BD | 0x26BE | 0x26C4 | 0x26C5 | 0x26C8 | 0x26CE | 0x26CF | 0x26D1 | 0x26D3 | 0x26D4
        | 0x26E9 | 0x26EA | 0x26F0..=0x26F5 | 0x26F7..=0x26FA | 0x26FD | 0x2702 | 0x2705 | 0x2708..=0x270D | 0x270F | 0x2712
        | 0x2714 | 0x2716 | 0x271D | 0x2721 | 0x2728 | 0x2733 | 0x2734 | 0x2744 | 0x2747 | 0x274C | 0x274E | 0x2753..=0x2755
        | 0x2757 | 0x2763 | 0x2764 | 0x2795..=0x2797 | 0x27A1 | 0x27B0 | 0x27BF | 0x2B1B | 0x2B1C | 0x2B50 | 0x2B55 | 0xFE0F
        | 0x1F000..=0x1F0FF | 0x1F170 | 0x1F171 | 0x1F17E | 0x1F17F | 0x1F18E | 0x1F191..=0x1F19A | 0x1F1E6..=0x1F64F
        | 0x1F680..=0x1F6FF | 0x1F7E0..=0x1F7FF | 0x1F900..=0x1FAFF)
}

/// Each character of a text that nobody could see, and where it is. A joiner between letters that take
/// one is part of the word, and one between emoji makes them one.
pub fn hidden(said: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    let mut before = None;
    said.char_indices().filter(move |(_, c)| {
        let was = before.replace(*c);
        match c {
            '\u{200C}' | '\u{200D}' if was.is_some_and(joins) => false,
            '\u{200D}' if was.is_some_and(is_emoji) => false,
            _ if was.is_some_and(|was| picks(*c, was)) => false,
            _ => is_invisible(*c) || (is_control(*c) && !matches!(c, '\n' | '\t')),
        }
    })
}

/// Text with what can't be seen shown as �, besides line ends and tabs. A body or a commit message from
/// someone else's repository may hold escapes that would retitle the terminal, write its clipboard, or
/// hide what's there.
pub fn harmless(said: &str) -> Cow<'_, str> {
    let mut found = hidden(said).peekable();
    if found.peek().is_none() {
        return Cow::Borrowed(said);
    }
    let mut out = String::with_capacity(said.len() + 8);
    let mut at = 0;
    for (n, c) in found {
        out.push_str(text::slice(said, at, n));
        out.push('\u{fffd}');
        at = n + c.len_utf8();
    }
    out.push_str(text::slice_from(said, at));
    Cow::Owned(out)
}

pub(crate) fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// Text from a file, made one line: what else it holds can't look like a line that hark wrote.
pub(crate) fn one_line(said: &str) -> Cow<'_, str> {
    if said.contains(|c| is_line_end(c) || c == '\t') || hidden(said).next().is_some() {
        let lines = said.replace(|c| is_line_end(c) || c == '\t', " ");
        return Cow::Owned(harmless(&lines).into_owned());
    }
    Cow::Borrowed(said)
}

/// Text from a file that hark says among words of its own, such as a title: one line, with one space at a time,
/// since two part one thing from the next.
pub(crate) fn one_run(said: &str) -> Cow<'_, str> {
    let said = one_line(said);
    let wide = |c: char| c.is_whitespace() && c != '\u{3000}';
    let plain = !said.contains(|c| wide(c) && c != ' ') && !said.contains("  ") && !said.contains("\u{3000}\u{3000}");
    if plain {
        said
    } else {
        Cow::Owned(text::join(
            said.split(char::is_whitespace).filter(|w| !w.is_empty()),
            " ",
        ))
    }
}

/// What keeps a text from being one line that can all be seen, if anything.
pub(crate) fn line_problem(said: &str) -> Option<String> {
    if said.contains(is_line_end) {
        return Some("must be one line".to_owned());
    }
    let (at, c) = hidden(said)
        .next()
        .or_else(|| said.char_indices().find(|(_, c)| *c == '\t'))?;
    let what = if is_control(c) {
        "a control character"
    } else {
        "a character that can't be seen"
    };
    let before: Vec<char> = text::slice_to(said, at).chars().rev().take(12).collect();
    let after = match before.is_empty() {
        true => "at its start".to_owned(),
        false => format!("after '{}'", harmless(&before.into_iter().rev().collect::<String>())),
    };
    Some(format!(
        "has {what}, U+{:04X}, {after}: type that part again",
        u32::from(c)
    ))
}

/// The first emoji in a text, whole: a flag or a family is several characters.
pub(crate) fn emoji_in(said: &str) -> Option<&str> {
    let start = said.find(is_emoji)?;
    let rest = text::slice_from(said, start);
    let end = rest
        .find(|c| !is_emoji(c) && !matches!(c, '\u{200D}' | '\u{E0020}'..='\u{E007F}'))
        .unwrap_or(rest.len());
    Some(text::slice_to(rest, end))
}

/// Text in the form it's kept in: letters and their marks as one character, where there is one.
pub(crate) fn composed(said: &str) -> Cow<'_, str> {
    if said.is_ascii() || is_nfc_quick(said.chars()) == IsNormalized::Yes {
        return Cow::Borrowed(said);
    }
    Cow::Owned(said.nfc().collect())
}

/// Text as searches compare it: in lower case, and the same however its letters were typed.
pub fn folded(said: &str) -> String {
    match composed(said) {
        Cow::Borrowed(said) => said.to_lowercase(),
        Cow::Owned(said) => said.to_lowercase(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_cant_be_seen_is_found() {
        for c in [
            '\u{200B}',
            '\u{202E}',
            '\u{2066}',
            '\u{FEFF}',
            '\u{E0041}',
            '\u{AD}',
            '\u{200E}',
            '\u{3164}',
            '\u{7F}',
            '\u{9B}',
            '\u{1B}',
        ] {
            assert_eq!(hidden(&format!("a{c}b")).count(), 1, "{:04X}", u32::from(c));
            assert_eq!(harmless(&format!("a{c}b")), "a\u{FFFD}b");
            assert!(
                line_problem(&format!("a{c}b"))
                    .unwrap_or_default()
                    .contains(&format!("U+{:04X}", u32::from(c)))
            );
        }
        // One that picks a look is fine after what has several, and no more than one.
        for said in [
            "❤\u{FE0F}",
            "1\u{FE0F}\u{20E3}",
            "葛\u{E0100}",
            "⚠\u{FE0E}",
            "ᠠ\u{180B}",
        ] {
            assert_eq!(hidden(said).count(), 0, "{said}");
        }
        for (said, many) in [
            ("o\u{FE01}", 1),
            ("o\u{E0110}\u{E0120}", 2),
            ("葛\u{E0100}\u{E0101}", 1),
            ("❤\u{FE0F}\u{FE0F}\u{FE03}", 2),
        ] {
            assert_eq!(hidden(said).count(), many, "{said}");
        }
        for c in ['\u{FFF3}', '\u{1BCA1}', '\u{1D175}', '\u{2800}'] {
            assert_eq!(hidden(&format!("a{c}")).count(), 1);
        }
        // A joiner is a trick among Latin letters, and spelling in Persian and Hindi.
        assert_eq!(hidden("ad\u{200D}min").count(), 1);
        for word in [
            "می\u{200C}خواهم",
            "क्\u{200D}ष",
            "👩\u{200D}💻",
            "日本語",
            "café",
            "cafe\u{301}",
            "שלום",
        ] {
            assert_eq!(hidden(word).count(), 0, "{word}");
        }
    }

    #[test]
    fn emoji_are_told_from_signs() {
        for said in [
            "🎉",
            "✅",
            "⚠️",
            "⚠",
            "❤",
            "👩\u{200D}💻",
            "🇫🇷",
            "1️⃣",
            "⭐",
            "🏴\u{E0067}\u{E007F}",
        ] {
            assert_eq!(
                emoji_in(&format!("a {said} b")).map(|e| e.trim_start_matches('1')),
                Some(said.trim_start_matches('1'))
            );
        }
        for said in ["a → b", "© 2026", "Foo™", "✓ ok", "½ ≤ ∞", "日本語", "№ 5", "•", "♯"] {
            assert_eq!(emoji_in(said), None);
        }
    }

    #[test]
    fn what_a_file_says_stays_in_its_place() {
        assert_eq!(one_line("a\nb\u{2028}c\r\u{1b}d\te"), "a b c \u{FFFD}d e");
        assert_eq!(one_run("Wipe  it   ready\n\u{a0} ○"), "Wipe it ready ○");
        assert_eq!(one_run("東京\u{3000}駅"), "東京\u{3000}駅");
    }

    #[test]
    fn both_ways_to_write_a_letter_are_one() {
        assert_eq!(composed("cafe\u{301}"), "café");
        assert_eq!(folded("CAFE\u{301}"), folded("Café"));
        assert_eq!(
            folded("한글"),
            folded("\u{1112}\u{1161}\u{11AB}\u{1100}\u{1173}\u{11AF}")
        );
    }
}
