//! Design documents: their headings, the anchors GitHub gives them, and which items link where.
//!
//! This lets `check` catch a link to a section that does not exist, and the TUI show which parts of
//! a design have items pointing at them.

use std::{
    borrow::Cow,
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
    format::ids::{has_scheme, link_targets, split_any_name},
    format::item::ItemId,
    text,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    pub level: usize,
    /// As rendered: escapes resolved, inline markup removed.
    pub text: String,
    /// GitHub's anchor for it, with -1, -2 … for repeats.
    pub anchor: String,
    pub line: usize,
}

/// A link to a design document, as a body has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocRef {
    pub location: String,
    /// Empty for a link to the whole document.
    pub anchor: String,
    pub href: String,
}

/// An item's link to a design document, and where that is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocLink {
    pub item: ItemId,
    pub path: PathBuf,
    pub anchor: String,
    pub href: String,
}

/// A heading's text as rendered: links reduced to their text, code and emphasis markers dropped,
/// backslash escapes resolved. `Where io\_uring pays` becomes `Where io_uring pays`.
pub(crate) fn heading_text(raw: &str) -> String {
    let mut plain = String::new();
    let mut rest = raw;
    while let Some(open) = rest.find('[') {
        let Some(close) = text::slice_from(rest, open).find(']').map(|n| open + n) else {
            break;
        };
        if text::slice_from(rest, close + 1).starts_with('(') {
            let Some(end) = text::slice_from(rest, close).find(')').map(|n| close + n) else {
                break;
            };
            let before = text::slice_to(rest, open);
            plain.push_str(before.strip_suffix('!').unwrap_or(before));
            plain.push_str(text::slice(rest, open + 1, close));
            rest = text::slice_from(rest, end + 1);
        } else {
            plain.push_str(text::slice_to(rest, close + 1)); // no link, and nor is any that starts inside it
            rest = text::slice_from(rest, close + 1);
        }
    }
    plain.push_str(rest);
    let chars: Vec<char> = plain.chars().filter(|c| !matches!(c, '`' | '*')).collect();
    let mut out = String::new();
    let mut at = 0;
    while let Some(&c) = chars.get(at) {
        if c == '\\'
            && let Some(&escaped) = chars.get(at + 1)
        {
            out.push(escaped);
            at += 2;
        } else if c == '_' {
            // _emphasis_, but not snake_case.
            let run = chars.iter().skip(at).take_while(|c| **c == '_').count();
            let within = at
                .checked_sub(1)
                .and_then(|n| chars.get(n))
                .is_some_and(|c| text::is_word(*c))
                && chars.get(at + run).is_some_and(|c| text::is_word(*c));
            if within {
                out.extend(std::iter::repeat_n('_', run));
            }
            at += run;
        } else {
            out.push(c);
            at += 1;
        }
    }
    out.trim().to_owned()
}

/// GitHub's anchor for a heading's text: lower case, punctuation dropped, spaces to hyphens.
pub fn anchor(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter(|c| text::is_word(*c) || matches!(c, '-' | ' '))
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

/// The fence a line opens or closes, and what follows it.
fn fence(line: &str) -> Option<(char, usize, &str)> {
    let line = line.trim_start();
    let mark = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let rest = line.trim_start_matches(mark);
    let length = line.len() - rest.len();
    (length >= 3).then_some((mark, length, rest))
}

/// The text with fenced code blocks blanked out, at the same length and with the same lines, so a
/// `# comment` in one is never taken for a heading. A fence that's never closed isn't one: better to
/// read the rest as it's written than to lose every section after it.
pub(crate) fn mask_fences(text: &str) -> Cow<'_, str> {
    if !text.contains("```") && !text.contains("~~~") {
        return Cow::Borrowed(text);
    }
    let mut lines: Vec<Cow<'_, str>> = text.split('\n').map(Cow::Borrowed).collect();
    let mut open: Option<(usize, char, usize)> = None;
    for n in 0..lines.len() {
        let Some((mark, length, rest)) = lines.get(n).and_then(|l| fence(l)) else {
            continue;
        };
        match open {
            // A backtick after the fence makes it inline code.
            None if !(mark == '`' && rest.contains('`')) => open = Some((n, mark, length)),
            Some((start, opened, least)) if mark == opened && length >= least && rest.trim().is_empty() => {
                for line in lines.iter_mut().take(n + 1).skip(start) {
                    *line = Cow::Owned(" ".repeat(line.len()));
                }
                open = None;
            }
            _ => {}
        }
    }
    Cow::Owned(lines.join("\n"))
}

pub fn headings(markdown: &str) -> Vec<Heading> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::new();
    for (n, line) in mask_fences(markdown).lines().enumerate() {
        let after = line.trim_start_matches('#');
        let level = line.len() - after.len();
        if !(1..=6).contains(&level) || !after.starts_with(char::is_whitespace) {
            continue;
        }
        let text = heading_text(after.trim().trim_end_matches('#').trim_end());
        let base = anchor(&text);
        let count = seen.entry(base.clone()).or_default();
        let anchor = if *count == 0 { base } else { format!("{base}-{count}") };
        *count += 1;
        out.push(Heading {
            level,
            text,
            anchor,
            line: n + 1,
        });
    }
    out
}

/// Links in a body to Markdown files other than items, the design documents, as written.
pub fn doc_refs(body: &str) -> Vec<DocRef> {
    link_targets(body)
        .filter_map(|range| {
            let href = text::slice(body, range.start, range.end);
            let (location, anchor) = href.split_once('#').unwrap_or((href, ""));
            let name = location.rsplit('/').next().unwrap_or_default();
            let wanted = location.ends_with(".md") && !has_scheme(href) && split_any_name(name).is_none();
            wanted.then(|| DocRef {
                location: location.to_owned(),
                anchor: anchor.to_owned(),
                href: href.to_owned(),
            })
        })
        .collect()
}

/// Links in a body to anything else in the repository, such as source files or folders, as written: neither
/// items, nor Markdown documents, nor web addresses, nor places in the same file.
pub fn other_refs(body: &str) -> Vec<String> {
    link_targets(body)
        .filter_map(|range| {
            let href = text::slice(body, range.start, range.end);
            let location = href.split('#').next().unwrap_or_default();
            let name = location.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
            let wanted = !location.is_empty()
                && !location.ends_with(".md")
                && !has_scheme(href)
                && split_any_name(name).is_none();
            wanted.then(|| location.to_owned())
        })
        .collect()
}

/// The top of the repository that a plan is in, or what's around the plan if it's in none: documents are
/// read from there, and nowhere else on the machine.
pub fn around(plan: &Path) -> PathBuf {
    let plan = resolved(plan);
    let top = plan.ancestors().skip(1).find(|a| a.join(".git").exists());
    top.or_else(|| plan.parent()).unwrap_or(&plan).to_owned()
}

/// Where a path leads, through symlinks, as far as it exists; the rest is taken as written.
pub fn resolved(path: &Path) -> PathBuf {
    if let Ok(real) = fs::canonicalize(path) {
        return real;
    }
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => {
                out.push(other);
                if let Ok(real) = fs::canonicalize(&out) {
                    out = real;
                }
            }
        }
    }
    out
}

/// Every design document asked about, with its headings, read once per file.
#[derive(Debug, Default)]
pub struct DocIndex {
    resolved: HashMap<PathBuf, PathBuf>,
    headings: HashMap<PathBuf, Option<Vec<Heading>>>,
}

impl DocIndex {
    /// Where a link from a file in `directory` goes. Items in a bucket link to the same few
    /// documents, so the filesystem is asked once per document and bucket, not once per link.
    pub(crate) fn resolve(&mut self, directory: &Path, location: &str) -> PathBuf {
        let path = directory.join(location);
        self.resolved.entry(path).or_insert_with_key(|p| resolved(p)).clone()
    }

    /// The document's headings, or None if it does not exist.
    pub fn headings(&mut self, path: &Path) -> Option<&[Heading]> {
        if !self.headings.contains_key(path) {
            let found = path.is_file().then(|| {
                fs::read(path)
                    .map(|b| headings(&String::from_utf8_lossy(&b)))
                    .unwrap_or_default()
            });
            self.headings.insert(path.to_owned(), found);
        }
        self.headings.get(path)?.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_have_githubs_anchors() {
        let text = "# One `two`\n```\n# not\n```\n## Where io\\_uring *pays* ##\n## One two\n### [A link](x.md), _so_ snake_case!\n#no\n";
        let found: Vec<_> = headings(text)
            .into_iter()
            .map(|h| (h.level, h.text, h.anchor, h.line))
            .collect();
        let want = [
            (1, "One two", "one-two", 1),
            (2, "Where io_uring pays", "where-io_uring-pays", 5),
            (2, "One two", "one-two-1", 6),
            (3, "A link, so snake_case!", "a-link-so-snake_case", 7),
        ];
        assert_eq!(found, want.map(|(l, t, a, n)| (l, t.to_owned(), a.to_owned(), n)));
    }

    #[test]
    fn an_unclosed_fence_hides_nothing() {
        assert_eq!(headings("```\n# a\n").len(), 1);
        assert_eq!(mask_fences("~~~~\nab\n~~~\n~~~~\nx"), "    \n  \n   \n    \nx");
    }

    #[test]
    fn other_refs_are_files_that_arent_items_or_documents() {
        let found = other_refs(
            "[a](../../docs/d.md#s) [b](T00001-x.md) [c](https://x.org/a) [d](e.txt) [e](#x) [f](../src/#y) [g](nothere)",
        );
        assert_eq!(found, ["e.txt", "../src/", "nothere"]);
    }

    #[test]
    fn doc_refs_leave_out_items_and_the_web() {
        let found = doc_refs("[a](../../docs/d.md#s) [b](T00001-x.md) [c](https://x.org/a.md) [d](e.txt) [e](#x)");
        assert_eq!(
            found
                .iter()
                .map(|d| (d.location.as_str(), d.anchor.as_str()))
                .collect::<Vec<_>>(),
            [("../../docs/d.md", "s")]
        );
    }
}
