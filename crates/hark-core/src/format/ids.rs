//! Item ids, and where each item's file lives.
//!
//! An id is the plan's prefix and five hex digits: `T0A3F1`, or with a prefix like `ACE-`,
//! `ACE-0A3F1`. The prefix is one to three letters, and a hyphen if the project wants one; it is set
//! when the plan starts and never changes. Five digits give a million ids; past that, ids grow a
//! digit rather than run out.
//!
//! Ids are always written in upper case. What people type is read generously: any case, and the
//! prefix's hyphen or not, so `t0a3f1` and `ACE0A3F1` find their item.
//!
//! Files are sharded by id, so no directory grows past a few hundred entries: an item lives in
//! `tasks/<bucket>/` or `archive/<bucket>/`, the bucket being the id's first three digits, so
//! `T0A3F1` is in `tasks/0A3/`. Each bucket holds 256 ids, and once full it stops changing.
//!
//! A file's name is its id, a few random letters and digits, and words from its first title:
//! `T0A3F1-b7-retry-sync.md`. The random part is what tells two items apart when two clones, neither knowing
//! of the other's, give both the same id and the same title. Named alike, git would take them for one file and
//! merge them; with two names it keeps both, and the hooks give one another id. It means nothing else: all
//! that follows the id is one name, the slug, which never changes and which nothing takes apart but to leave
//! the random part out of a branch's name. So names with none, or with a longer one, live side by side.

use std::ops::Range;

use crate::{format::item::ItemId, text};

/// Hex digits in an id; more only past 0xFFFFF.
const DIGITS: usize = 5;

/// What's wrong with an id prefix, if anything.
pub(crate) fn prefix_problem(prefix: &str) -> Option<&'static str> {
    let letters = prefix.strip_suffix('-').unwrap_or(prefix);
    let fine = (1..=3).contains(&letters.len()) && letters.bytes().all(|b| b.is_ascii_uppercase());
    (!fine).then_some("one to three capital letters, and a hyphen if you want one: T, BUG, or ACE-")
}

/// A prefix of hex letters with no hyphen: ACE0A3F1 reads like a git hash. ACE- doesn't.
pub(crate) fn reads_like_a_hash(prefix: &str) -> bool {
    prefix.bytes().all(|b| matches!(b, b'A'..=b'F'))
}

fn is_hex(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_upper_hex(text: &str) -> bool {
    text.len() >= DIGITS && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'A'..=b'F'))
}

/// The random part of a new item's file name: this many letters and digits, one of them a digit at least, so
/// that it's never a word. Not a secret: it only has to differ from what another clone would make.
pub(crate) fn random_part(length: usize) -> String {
    use std::hash::{BuildHasher, Hasher};
    const LETTERS: &[u8; 36] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    if length == 0 {
        return String::new();
    }
    loop {
        // Each is seeded anew, from what the system gives the process.
        let mut left = std::collections::hash_map::RandomState::new().build_hasher().finish();
        let mut next = || {
            let letter = LETTERS.get((left % 36) as usize).copied().unwrap_or(b'0');
            left /= 36;
            char::from(letter)
        };
        let made: String = (0..length).map(|_| next()).collect();
        if has_digit(&made) {
            return made;
        }
    }
}

fn has_digit(text: &str) -> bool {
    text.bytes().any(|b| b.is_ascii_digit())
}

/// The words of a slug, without the random part, if it starts with one: something with a digit in it that
/// the title, as a slug, doesn't start with.
pub(crate) fn words_of<'s>(slug: &'s str, title: &str) -> &'s str {
    match slug.split_once('-') {
        Some((first, words)) if has_digit(first) && text::slug(title).split('-').next() != Some(first) => words,
        _ => slug,
    }
}

fn is_slug(text: &str) -> bool {
    !text.is_empty()
        && text
            .split('-')
            .all(|w| !w.is_empty() && w.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9')))
}

/// Text without `prefix` at its start, in any case.
fn strip_ignoring_case<'t>(text: &'t str, prefix: &str) -> Option<&'t str> {
    let start = text.get(..prefix.len())?;
    start
        .eq_ignore_ascii_case(prefix)
        .then(|| text::slice_from(text, prefix.len()))
}

/// How one plan writes its ids.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ids {
    pub prefix: String,
}

/// The number that hexadecimal digits are. There's a limit well short of where adding one would overflow,
/// and far past where any plan gets.
fn number_in(digits: &str) -> Option<u64> {
    u64::from_str_radix(digits, 16).ok().filter(|n| *n < 1 << 48)
}

impl Ids {
    pub fn new(prefix: impl Into<String>) -> Self {
        Ids { prefix: prefix.into() }
    }

    fn letters(&self) -> &str {
        self.prefix.trim_end_matches('-')
    }

    pub fn format(&self, number: u64) -> ItemId {
        ItemId::new(format!("{}{number:05X}", self.prefix))
    }

    /// The number in an id, if it's one of this plan's.
    pub fn number(&self, id: &str) -> Option<u64> {
        number_in(id.strip_prefix(&self.prefix)?)
    }

    /// Whether this is an id just as this plan writes it.
    pub(crate) fn is_canonical(&self, id: &str) -> bool {
        id.strip_prefix(&self.prefix).is_some_and(is_upper_hex) && self.number(id).is_some()
    }

    /// The id for what someone wrote, in any case and with the prefix's hyphen or not; None if it
    /// isn't one of this plan's.
    pub fn parse(&self, typed: &str) -> Option<ItemId> {
        let rest = strip_ignoring_case(typed.trim(), self.letters())?;
        let digits = rest.strip_prefix('-').unwrap_or(rest);
        (digits.len() >= DIGITS && is_hex(digits))
            .then(|| number_in(digits))
            .flatten()
            .map(|n| self.format(n))
    }

    /// Like `parse`, but for a command's argument, where an id is expected: leading zeros and the
    /// prefix may be left out too, so `t9` and `9` are T00009. Not for prose or commit messages,
    /// where a short one could mean anything.
    pub fn typed(&self, typed: &str) -> Option<ItemId> {
        let typed = typed.trim();
        if let Some(id) = self.parse(typed) {
            return Some(id);
        }
        let after = strip_ignoring_case(typed, self.letters()).map(|rest| rest.strip_prefix('-').unwrap_or(rest));
        let digits = after.filter(|d| is_hex(d)).or_else(|| is_hex(typed).then_some(typed))?;
        number_in(digits).map(|n| self.format(n))
    }

    /// The id for one typed with the prefix, in any case, and without its leading zeros: `t9`, but not `9`, which could
    /// be anything. None for one that's whole.
    pub(crate) fn short(&self, typed: &str) -> Option<ItemId> {
        let rest = strip_ignoring_case(typed, self.letters())?;
        let digits = rest.strip_prefix('-').unwrap_or(rest);
        let is_short = digits.len() < DIGITS && is_hex(digits);
        is_short.then(|| number_in(digits)).flatten().map(|n| self.format(n))
    }

    /// Whether these are what may stand before an id's number, as it's typed: nothing, or the prefix with or without its
    /// hyphen.
    pub fn is_prefix(&self, typed: &str) -> bool {
        typed.is_empty() || typed.trim_end_matches('-').eq_ignore_ascii_case(self.letters())
    }

    /// The directory an item's file is in, under tasks/ or archive/.
    pub fn bucket(&self, id: &str) -> String {
        format!("{:03X}", self.number(id).unwrap_or(0) >> 8)
    }

    pub fn filename(&self, id: &str, slug: &str) -> String {
        format!("{id}-{slug}.md")
    }

    /// Where a file sits in tasks/ or archive/: `0A3/T0A3F1-slug.md`.
    pub fn place(&self, id: &str, name: &str) -> String {
        format!("{}/{name}", self.bucket(id))
    }

    /// The id and slug in a task file's name, or None if it isn't one's.
    pub(crate) fn split_name<'n>(&self, name: &'n str) -> Option<(&'n str, &'n str)> {
        let stem = name.strip_suffix(".md")?;
        let digits = stem.strip_prefix(&self.prefix)?;
        let end = self.prefix.len() + digits.find('-')?;
        let (id, slug) = (text::slice_to(stem, end), text::slice_from(stem, end + 1));
        (self.is_canonical(id) && is_slug(slug)).then_some((id, slug))
    }

    /// A pattern for git's extended regular expressions, matching every way this id may have been
    /// written. Use it as a word, case-insensitively.
    pub(crate) fn any_spelling(&self, id: &str) -> String {
        format!("{}-?{}", self.letters(), id.strip_prefix(&self.prefix).unwrap_or(id))
    }

    /// The ids in prose, such as a commit message, and where: in any case, but each with a digit in
    /// it, so a word like `tabbed` (T and the hex ABBED) is never taken for one.
    pub fn mentions(&self, text: &str) -> Vec<(Range<usize>, ItemId)> {
        let bytes = text.as_bytes();
        let alnum = |n: usize| bytes.get(n).is_some_and(u8::is_ascii_alphanumeric);
        let letters = self.letters();
        let mut out = Vec::new();
        let mut at = 0;
        while at < bytes.len() {
            let before = at.checked_sub(1).is_some_and(alnum);
            let start = at;
            at += 1;
            if before
                || !bytes
                    .get(start..start + letters.len())
                    .is_some_and(|b| b.eq_ignore_ascii_case(letters.as_bytes()))
            {
                continue;
            }
            let mut digits = start + letters.len();
            if bytes.get(digits) == Some(&b'-') {
                digits += 1;
            }
            let run = bytes.iter().skip(digits).take_while(|b| b.is_ascii_hexdigit()).count();
            let found = text::slice(text, digits, digits + run);
            if run < DIGITS || alnum(digits + run) || !found.bytes().any(|b| b.is_ascii_digit()) {
                continue;
            }
            if let Ok(number) = u64::from_str_radix(found, 16) {
                out.push((start..digits + run, self.format(number)));
                at = digits + run;
            }
        }
        out
    }

    /// The links in Markdown to task files: (path as written, id). Anchors and titles are left off,
    /// and so are web addresses, which may name some other plan's file.
    /// Links to items that go to a section of one: (id, the section's anchor).
    pub fn sections(&self, markdown: &str) -> Vec<(ItemId, String)> {
        link_targets(markdown)
            .filter_map(|range| {
                let target = text::slice(markdown, range.start, range.end);
                let (path, anchor) = target.split_once('#')?;
                let name = path.rsplit('/').next().unwrap_or_default();
                let (id, _) = self.split_name(name)?;
                (!has_scheme(path) && !anchor.is_empty()).then(|| (ItemId::from(id), anchor.to_owned()))
            })
            .collect()
    }

    pub fn links(&self, markdown: &str) -> Vec<(String, ItemId)> {
        link_targets(markdown)
            .filter_map(|range| {
                let target = text::slice(markdown, range.start, range.end);
                let path = target.split('#').next().unwrap_or_default();
                let name = path.rsplit('/').next().unwrap_or_default();
                let (id, _) = self.split_name(name)?;
                (!has_scheme(path)).then(|| (path.to_owned(), ItemId::from(id)))
            })
            .collect()
    }
}

/// Whether a link's target starts as a web address does: `https:`, `mailto:`.
pub fn has_scheme(target: &str) -> bool {
    target.split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-'))
    })
}

/// Where the target of each Markdown link is: `a.md#b` in `[text](a.md#b "a title")`, in `[text](<a.md#b>)`
/// and in `[name]: a.md#b`, the line that a `[text][name]` elsewhere leads to. Not in code, nor after a
/// backslash: what Markdown takes for a link, and only that.
pub(crate) fn link_targets(markdown: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    // Most text has nothing like a link, so it's only read as Markdown once something is found.
    let mut links: Option<Vec<Range<usize>>> = None;
    scanned(markdown).filter(move |target| {
        let links = links.get_or_insert_with(|| markdown_links(markdown));
        let at = links.partition_point(|l| l.start <= target.start);
        at.checked_sub(1)
            .and_then(|n| links.get(n))
            .is_some_and(|l| target.end <= l.end)
    })
}

/// Where each link, image and link reference definition is, by where it starts.
fn markdown_links(markdown: &str) -> Vec<Range<usize>> {
    use pulldown_cmark::{Event, Options, Parser, Tag};
    let mut events = Parser::new_ext(markdown, Options::empty()).into_offset_iter();
    let mut out: Vec<Range<usize>> = events
        .by_ref()
        .filter_map(|(event, at)| matches!(event, Event::Start(Tag::Link { .. } | Tag::Image { .. })).then_some(at))
        .collect();
    out.extend(events.reference_definitions().iter().map(|(_, def)| def.span.clone()));
    out.sort_by_key(|r| r.start);
    out
}

/// What looks like a link's target, read quickly, in code or not.
fn scanned(markdown: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    // Looking for what ends each of many links is one search when the last one's answer still holds.
    let next = |from: usize, known: &mut Option<usize>, ends: fn(char) -> bool| {
        if known.is_none_or(|k| k < from) {
            *known = Some(
                text::slice_from(markdown, from)
                    .find(ends)
                    .map_or(markdown.len(), |n| from + n),
            );
        }
        known.unwrap_or(markdown.len())
    };
    let (mut stops, mut closes) = (None, None);
    markdown.match_indices(']').filter_map(move |(at, _)| {
        match markdown.as_bytes().get(at + 1)? {
            b'(' => {
                let given = text::slice_from(markdown, at + 2);
                let start = at + 2 + (given.len() - given.trim_start_matches([' ', '\t', '\n']).len());
                let target = match angled(markdown, start) {
                    Some(target) => target?,
                    None => start..next(start, &mut stops, |c| c == ')' || c.is_whitespace()),
                };
                let closing = next(target.end, &mut closes, |c| c == ')');
                if target.is_empty() || target.len() > LONGEST || closing == markdown.len() {
                    return None;
                }
                let after = text::slice_from(markdown, target.end);
                let after = after.strip_prefix('>').unwrap_or(after);
                let titled = after.trim_start();
                let closed = titled.starts_with(')')
                    || titled.len() < after.len()
                        && match titled.chars().next()? {
                            '(' => text::slice_from(markdown, closing + 1).trim_start().starts_with(')'),
                            q @ ('"' | '\'') => text::slice_from(titled, 1)
                                .split_once(q)
                                .is_some_and(|(_, end)| end.trim_start().starts_with(')')),
                            _ => false,
                        };
                closed.then_some(target)
            }
            b':' => {
                // Back to the bracket before it only, or a line of nothing but these would be read for each.
                let open = text::slice_to(markdown, at)
                    .rfind(['[', ']', '\n'])
                    .filter(|n| text::slice_from(markdown, *n).starts_with('['))?;
                let spaces = text::slice_to(markdown, open)
                    .bytes()
                    .rev()
                    .take(4)
                    .take_while(|b| *b == b' ')
                    .count();
                let line = open - spaces;
                if line > 0 && !text::slice_to(markdown, line).ends_with('\n') {
                    return None;
                }
                let before = text::slice(markdown, line, at);
                let name = before.trim_start_matches(' ').strip_prefix('[')?;
                let indent = before.len() - name.len() - 1;
                if indent > 3 || name.trim().is_empty() || name.starts_with('^') || name.contains(['[', ']']) {
                    return None; // `[^1]:` is a footnote
                }
                let given = text::slice_from(markdown, at + 2);
                let start = at + 2 + (given.len() - given.trim_start_matches([' ', '\t']).len());
                let target = match angled(markdown, start) {
                    Some(target) => target?,
                    None => {
                        start
                            ..start
                                + text::slice_from(markdown, start)
                                    .find(char::is_whitespace)
                                    .unwrap_or(markdown.len() - start)
                    }
                };
                let after = text::slice_from(markdown, target.end);
                let rest = after
                    .strip_prefix('>')
                    .unwrap_or(after)
                    .split('\n')
                    .next()
                    .unwrap_or_default()
                    .trim();
                let titled = [('"', '"'), ('\'', '\''), ('(', ')')]
                    .iter()
                    .any(|(open, close)| rest.starts_with(*open) && rest.ends_with(*close));
                (!target.is_empty() && target.len() <= LONGEST && (rest.is_empty() || titled)).then_some(target)
            }
            _ => None,
        }
    })
}

/// The longest path of a link: no system opens a longer one.
const LONGEST: usize = 4096;

/// The target in angle brackets that starts here: None if what starts here isn't one, and Some(None) if it
/// never ends.
fn angled(markdown: &str, start: usize) -> Option<Option<Range<usize>>> {
    let inside = text::slice_from(markdown, start).strip_prefix('<')?;
    let end = inside
        .find(['>', '\n', '<'])
        .filter(|n| text::slice_from(inside, *n).starts_with('>'));
    Some(end.map(|n| start + 1..start + 1 + n))
}

/// The prefix, id and slug in the name of some plan's task file, before knowing which prefix that
/// plan uses: `ACE-` for ACE-0A3F1-slug.md.
pub fn split_any_name(name: &str) -> Option<(&str, &str, &str)> {
    let letters = name.bytes().take_while(u8::is_ascii_uppercase).count();
    // ACE0A3F1 is ACE and 0A3F1, or A and CE0A3F1: the longest prefix wins, as it's how ids are read.
    (1..=letters.min(3)).rev().find_map(|n| {
        let length = if name.as_bytes().get(n) == Some(&b'-') {
            n + 1
        } else {
            n
        };
        let prefix = text::slice_to(name, length);
        let ids = Ids::new(prefix);
        let (id, slug) = ids.split_name(name)?;
        Some((prefix, id, slug))
    })
}

/// Something typed that looks like an id of some plan, before knowing the plan's prefix: letters, a
/// hyphen or not, then hex digits, at least one a numeral (so a word like BEEF isn't one).
pub fn looks_like_id(typed: &str) -> bool {
    let letters = typed.bytes().take_while(u8::is_ascii_alphabetic).count();
    (1..=letters.min(3)).any(|n| {
        let rest = text::slice_from(typed, n);
        let digits = rest.strip_prefix('-').unwrap_or(rest);
        digits.len() >= DIGITS && is_hex(digits) && digits.bytes().any(|b| b.is_ascii_digit())
    })
}

/// The id in a plan file's path, as git lists it, whatever the prefix: None for any other file.
pub(crate) fn id_in_path(path: &str) -> Option<&str> {
    let mut parts = path.rsplit('/');
    let (name, bucket, top) = (parts.next()?, parts.next()?, parts.next()?);
    let in_bucket = bucket.len() >= 3 && bucket.bytes().all(|b| matches!(b, b'0'..=b'9' | b'A'..=b'F'));
    (in_bucket && matches!(top, "tasks" | "archive"))
        .then(|| split_any_name(name).map(|(_, id, _)| id))
        .flatten()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_random_part_is_never_a_word_and_comes_off_again() {
        for length in 1..=8 {
            let made: std::collections::HashSet<String> = (0..50).map(|_| random_part(length)).collect();
            assert!(made.len() > 1, "{made:?}");
            assert!(
                made.iter().all(|m| m.len() == length && is_slug(m) && has_digit(m)),
                "{made:?}"
            );
        }
        assert_eq!(random_part(0), "");
        assert_eq!(words_of("b7-fix-crash", "Fix crash"), "fix-crash");
        assert_eq!(words_of("b7-fix-crash", "Another title"), "fix-crash");
        assert_eq!(words_of("fix-crash", "Fix crash"), "fix-crash");
        assert_eq!(words_of("2027-roadmap", "2027 roadmap"), "2027-roadmap");
        assert_eq!(words_of("b7-2027-roadmap", "2027 roadmap"), "2027-roadmap");
    }

    #[test]
    fn typed_ids_are_read_generously() {
        let ids = Ids::new("ACE-");
        for typed in ["ACE-0A3F1", "ace0a3f1", "a3f1", "ace-a3f1", " 0A3F1 "] {
            assert_eq!(ids.typed(typed).unwrap().as_str(), "ACE-0A3F1", "{typed}");
        }
        assert!(ids.typed("xyz").is_none() && ids.typed("").is_none() && ids.parse("a3f1").is_none());
        assert_eq!(Ids::new("T").format(0xFFFFF + 1).as_str(), "T100000");
    }

    #[test]
    fn mentions_need_a_digit_and_stand_alone() {
        let ids = Ids::new("T");
        let found: Vec<_> = ids
            .mentions("t00001, xT00002 tabbed T-00003. (T00004) T00005x é_T00006")
            .into_iter()
            .map(|(_, i)| i.to_string())
            .collect();
        assert_eq!(found, ["T00001", "T00003", "T00004", "T00006"]);
    }

    #[test]
    fn links_skip_other_plans_and_need_a_close() {
        let ids = Ids::new("T");
        let text = "[a](../000/T00001-x.md) [b](T00002-y-z.md#part \"a title\") [c](https://x.org/T00003-x.md) [d](T00004-x.md";
        let found: Vec<_> = ids.links(text).into_iter().map(|(p, _)| p).collect();
        assert_eq!(found, ["../000/T00001-x.md", "T00002-y-z.md"]);
    }

    /// What Markdown doesn't take for a link isn't one: in code, fenced or indented, or after a backslash.
    #[test]
    fn links_are_what_markdown_says_they_are() {
        let ids = Ids::new("T");
        let text = "`[a](T00001-x.md)` \\[b](T00002-x.md)\n\n```\n[c](T00003-x.md)\n```\n\n    [d](T00004-x.md)\n\n\
                    [e](T00005-x.md) ![f](T00006-x.md) [g][r]\n\n[r]: T00007-x.md\n";
        let found: Vec<_> = ids.links(text).into_iter().map(|(p, _)| p).collect();
        assert_eq!(found, ["T00005-x.md", "T00006-x.md", "T00007-x.md"]);
    }

    #[test]
    fn names_of_any_plan_split() {
        assert_eq!(split_any_name("ACE-0A3F1-a-b.md"), Some(("ACE-", "ACE-0A3F1", "a-b")));
        assert_eq!(split_any_name("T0A3F1-a.md"), Some(("T", "T0A3F1", "a")));
        assert_eq!(split_any_name("T0A3F1-A.md"), None);
        assert_eq!(id_in_path(".plan/tasks/0A3/T0A3F1-a.md"), Some("T0A3F1"));
        assert_eq!(id_in_path("docs/T0A3F1-a.md"), None);
    }

    #[test]
    fn a_word_isnt_an_id_nor_a_path_an_address() {
        for (typed, is) in [
            ("T00001", true),
            ("ace-0a3f1", true),
            ("t1", false),
            ("T0001", false),
            ("ABBEEF", false),
            ("Tbeefed", false),
            ("Tomato5", false),
        ] {
            assert_eq!(looks_like_id(typed), is, "{typed}");
        }
        for (target, is) in [
            ("https://x", true),
            ("mailto:a@b", true),
            ("a b:c", false),
            ("a/b:c.md", false),
            ("4:3", false),
            ("x.md", false),
        ] {
            assert_eq!(has_scheme(target), is, "{target}");
        }
    }
}
