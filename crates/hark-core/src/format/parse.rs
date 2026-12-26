//! One task file, read on its own: its frontmatter and body, checked as far as the file alone can
//! say. Nothing here knows about the rest of the plan, so what a file gives depends on its bytes and
//! name only, and the store can keep it.

use std::{borrow::Cow, collections::HashSet, str, sync::Arc};
use unicode_normalization::char::is_combining_mark;

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::{
    NAME,
    change::edit::{end_of, field_of},
    change::list::in_shape,
    format::characters::{emoji_in, harmless, is_control, is_line_end, line_problem},
    format::docs::{DocRef, doc_refs, mask_fences, other_refs},
    format::front::Field,
    format::ids::Ids,
    format::item::{Handle, Impact, ItemId, Kind, Record, Status},
    format::units::{Estimate, parse_date_field},
    format::wait::Wait,
    format::yaml::{self, Map, Value},
    people,
    plan::report::{self, Severity},
    text,
};

/// Titles longer than this are warned of.
pub(crate) const LONG_TITLE: usize = 120;

/// Everything a task file says on its own: the item, what's wrong inside the file, and the links in
/// its body, as written. Whether a link leads anywhere, or a parent exists, depends on the rest of
/// the plan, and is checked there.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Facts {
    /// None for a file too broken to be an item.
    pub item: Option<Arc<Record>>,
    pub problems: Vec<(Severity, String)>,
    /// Why its file can't be taken for what anyone wrote: a merge stopped in it. What's here is your side's.
    pub conflict: Option<String>,
    /// Whether its `requires` isn't written as hark writes it: see `change::tidy`.
    pub to_tidy: bool,
    /// (path as written, id).
    pub task_links: Vec<(String, ItemId)>,
    /// Links to a section of an item: (id, the section's anchor).
    #[serde(default)]
    pub sections: Vec<(ItemId, String)>,
    pub doc_refs: Vec<DocRef>,
    /// Links to other files in the repository, as written.
    #[serde(default)]
    pub other_refs: Vec<String>,
}

/// A file in its two parts: what's between the first two lines of `---`, and all that follows them. Blanks after
/// either don't matter, nor whether the file ends there.
pub fn parts(file: &str) -> Option<(&str, &str)> {
    let fence = |line: &str| line.trim_end() == "---";
    let (_, rest) = file.split_once('\n').filter(|(first, _)| fence(first))?;
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        if fence(line) {
            return Some((
                text::slice_to(rest, at).strip_suffix('\n').unwrap_or_default(),
                text::slice_from(rest, at + line.len()),
            ));
        }
        at += line.len();
    }
    None
}

/// A task file's text, with Unix line endings, or what's wrong with it.
pub(crate) fn decode(data: &[u8]) -> Result<Cow<'_, str>, String> {
    let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
    match str::from_utf8(data) {
        Ok(text) if text.contains('\r') => Ok(Cow::Owned(text.replace("\r\n", "\n"))),
        Ok(text) => Ok(Cow::Borrowed(text)),
        Err(e) => {
            let before = data.get(..e.valid_up_to()).unwrap_or_default();
            let byte = data.get(e.valid_up_to()).copied().unwrap_or_default();
            Err(format!(
                "not UTF-8 text: byte 0x{byte:02x} on line {}",
                before.iter().filter(|b| **b == b'\n').count() + 1
            ))
        }
    }
}

/// The Markdown after a task file's frontmatter.
pub(crate) fn body_of(data: &[u8]) -> String {
    let text = loose_text(data);
    parts(&text).map(|(_, body)| body.to_owned()).unwrap_or_default()
}

/// A file's frontmatter and body, as well as they can be read: what isn't UTF-8 replaced, and a file with no
/// frontmatter that reads all body. For files as they were, which have to be taken as they come.
pub(crate) fn loosely(data: &[u8]) -> (Map, String) {
    let text = loose_text(data);
    match split(&text) {
        Ok((front, body)) => (front, body.to_owned()),
        Err(_) => (Map::default(), text),
    }
}

fn loose_text(data: &[u8]) -> String {
    String::from_utf8_lossy(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data)).replace("\r\n", "\n")
}

/// A task file's frontmatter and body, or what's wrong with it.
pub fn split(file: &str) -> Result<(Map, &str), String> {
    if !file.lines().next().is_some_and(|first| first.trim_end() == "---") {
        return Err("missing frontmatter: the file must start with '---'".to_owned());
    }
    let (front, body) = parts(file).ok_or("unterminated frontmatter: it ends with a line of '---'")?;
    match yaml::load(front) {
        Ok(Value::Map(meta)) => Ok((meta, body)),
        Ok(_) => Err("frontmatter must be a mapping".to_owned()),
        Err(mut e) => {
            e.line += 1; // the file's line, not the frontmatter's
            Err(format!("frontmatter is not valid YAML: {e}"))
        }
    }
}

/// What's wrong with a label, if anything: it's one lower-case word, or several joined by hyphens.
pub(crate) fn label_problem(label: &str) -> Option<String> {
    if let Some(why) = line_problem(label) {
        return Some(format!("label '{}' {why}", harmless(label).replace(is_line_end, " ")));
    }
    // A vowel in Hindi or Thai is a mark on the letter before it, and so is the accent of an é in two parts.
    let fine = |c: char| {
        text::is_word(c) || is_combining_mark(c) || matches!(c, '.' | '+' | '/' | '-' | '\u{200C}' | '\u{200D}')
    };
    let lower = label.to_lowercase();
    let ends = label.starts_with(|c| c == '-' || is_combining_mark(c)) || label.ends_with('-');
    if label == lower && !ends && label.chars().any(text::is_word) && label.chars().all(fine) {
        return None;
    }
    if let Some(emoji) = emoji_in(label) {
        return Some(format!(
            "label '{label}' has an emoji, {emoji}: labels are words, to be typed and searched for"
        ));
    }
    let better = text::join(lower.split(|c| !fine(c)).filter(|w| !w.is_empty()), "-");
    let better = better.trim_matches('-');
    let hint = if !better.chars().any(text::is_word) {
        String::new()
    } else {
        format!(": {better}")
    };
    Some(format!(
        "label '{label}' should be lower case, with hyphens for spaces{hint}"
    ))
}

/// What's wrong inside one file, gathered, so that every bad value is told at once, not one a run.
#[derive(Default)]
struct Problems(Vec<(Severity, String)>);

impl Problems {
    fn error(&mut self, message: impl Into<String>) {
        self.0.push((Severity::Error, message.into()));
    }

    fn warn(&mut self, message: impl Into<String>) {
        self.0.push((Severity::Warning, message.into()));
    }

    /// The value, or an error told and nothing.
    fn check<T, E: ToString>(&mut self, read: Result<T, E>) -> Option<T> {
        read.map_err(|e| self.error(e.to_string())).ok()
    }
}

/// A text that a merge stopped in, as it was on your side, and the line of the first marker. None if git has
/// left none in it. Ones shown in a block of code are only an example.
pub(crate) fn conflicted(file: &str) -> Option<(String, usize)> {
    #[derive(PartialEq)]
    enum In {
        Both,
        Ours,
        Theirs,
    }
    if !file.contains("<<<<<<< ") {
        return None;
    }
    let masked = mask_fences(file);
    let (mut at, mut first, mut out) = (In::Both, None, String::with_capacity(file.len()));
    for (n, (line, shown)) in file.split_inclusive('\n').zip(masked.split_inclusive('\n')).enumerate() {
        match at {
            In::Both if shown.starts_with("<<<<<<< ") => {
                first = first.or(Some(n + 1));
                at = In::Ours;
            }
            In::Ours if line.starts_with("||||||| ") || line.trim_end() == "=======" => at = In::Theirs,
            In::Theirs if line.starts_with(">>>>>>> ") => at = In::Both,
            In::Theirs => {}
            _ => out.push_str(line),
        }
    }
    first.filter(|_| at == In::Both).map(|line| (out, line))
}

/// Everything a task file says on its own, from its bytes and its name alone.
pub(crate) fn read_facts(data: &[u8], name: &str, ids: &Ids) -> Facts {
    let file = match decode(data) {
        Ok(file) => file,
        Err(why) => {
            return Facts {
                problems: vec![(Severity::Error, why)],
                ..Facts::default()
            };
        }
    };
    let Some((ours, line)) = conflicted(&file) else {
        return facts_of(&file, name, ids);
    };
    let why = format!(
        "has git conflict markers, from line {line}: keep what you want of each side, and take the markers out"
    );
    Facts {
        conflict: Some(why),
        to_tidy: false,
        ..facts_of(&ours, name, ids)
    }
}

fn is_to_tidy(file: &str) -> bool {
    let front: Vec<&str> = parts(file).map_or_else(Vec::new, |(front, _)| front.split('\n').collect());
    let Some(start) = front.iter().rposition(|l| field_of(l) == Some(Field::Requires.name())) else {
        return false;
    };
    let lines = front.get(start..end_of(&front, start)).unwrap_or_default();
    let lines: Vec<String> = lines.iter().map(|l| (*l).to_owned()).collect();
    in_shape(&lines).is_some()
}

fn facts_of(file: &str, name: &str, ids: &Ids) -> Facts {
    let mut problems = Problems::default();
    let broken = |message: String| Facts {
        problems: vec![(Severity::Error, message)],
        ..Facts::default()
    };
    let (meta, body) = match split(file) {
        Ok(parts) => parts,
        Err(why) => return broken(why),
    };
    let Some(item) = read_record(&meta, name, body, ids, &mut problems) else {
        return Facts {
            problems: problems.0,
            ..Facts::default()
        };
    };
    check_record(&item, body, ids, &mut problems);
    Facts {
        item: Some(Arc::new(item)),
        problems: problems.0,
        conflict: None,
        to_tidy: is_to_tidy(file),
        task_links: ids.links(body),
        sections: ids.sections(body),
        doc_refs: doc_refs(body),
        other_refs: other_refs(body),
    }
}

fn read_record(meta: &Map, name: &str, body: &str, ids: &Ids, problems: &mut Problems) -> Option<Record> {
    for key in meta.unknown_keys(Field::NAMES) {
        problems.0.push(report::unknown("field", &key, Field::NAMES));
    }
    for key in Field::REQUIRED.map(Field::name) {
        if meta.get(key).is_none() {
            problems.error(format!("missing field '{key}'"));
        }
    }
    let given = |key: &str| meta.get(key).filter(|v| **v != Value::Null);
    let mut string = |key: &str| -> Option<String> {
        let value = given(key)?;
        let found = value.as_str().map(str::to_owned);
        if found.is_none() {
            problems.error(format!("'{key}' must be text, not a list or a mapping"));
        }
        found
    };
    let (id, title, kind, status, parent, owner, duplicate) = (
        string("id"),
        string("title"),
        string("kind"),
        string("status"),
        string("parent"),
        string("owner"),
        string("duplicate"),
    );
    let impact = string("impact");
    if let Some(title) = &title {
        if title.trim().is_empty() {
            problems.error("'title' is empty");
        } else if title.chars().any(|c| is_control(c) || is_line_end(c))
            && let Some(why) = line_problem(title)
        {
            problems.error(format!("'title' {why}"));
        }
    }
    let mut strings = |key: &str| -> Vec<String> {
        match given(key).map(Value::as_strings) {
            None => Vec::new(),
            Some(Some(list)) => list.into_iter().map(str::to_owned).collect(),
            Some(None) => {
                problems.error(format!("'{key}' must be a list, like [a, b]"));
                Vec::new()
            }
        }
    };
    let (labels, assignees, watchers) = (strings("labels"), strings("assignees"), strings("watchers"));
    let teams = strings("teams");
    let (mut requires, mut waits) = (Vec::new(), Vec::new());
    match given("requires") {
        None => {}
        Some(Value::List(entries)) => {
            for entry in entries {
                if let Some(id) = entry.as_str() {
                    requires.push(ItemId::new(id.to_owned()));
                    continue;
                }
                let (wait, wrong) = Wait::read(entry);
                if waits.contains(&wait) && wrong.is_empty() {
                    problems.0.push((Severity::Slip, format!("requires has {wait} twice")));
                }
                waits.push(wait);
                problems.0.extend(wrong);
            }
        }
        Some(_) => problems.error("'requires' must be a list, with a line for each entry, like '- T00001'"),
    }
    if let (Some(id), Some((file_id, _))) = (&id, ids.split_name(name))
        && id != file_id
    {
        problems.error(format!("id {id} does not match the filename"));
    }
    if let Some(word) = &kind
        && Kind::parse(word).is_none()
    {
        problems.error(format!("kind '{word}' is not one of {}", Kind::WORDS.join(", ")));
    }
    if let Some(word) = &status
        && Status::parse(word).is_none()
    {
        problems.error(format!(
            "status '{word}' is not one of {}; if it isn't a slip, it may be from a newer {NAME}: upgrade this one",
            Status::WORDS.join(", ")
        ));
    }
    if let Some(word) = &impact
        && Impact::parse(word).is_none()
    {
        problems.error(format!("impact {}", Impact::problem(word)));
    }
    // Only null where a value is needed is left to tell: the rest has been.
    for (key, found) in Field::REQUIRED
        .map(Field::name)
        .iter()
        .zip([&id, &title, &kind, &status])
    {
        if found.is_none() && meta.get(key) == Some(&Value::Null) {
            problems.error(format!("'{key}' is empty"));
        }
    }
    let estimate = given("estimate").and_then(|v| problems.check(Estimate::parse(v)));
    let mut date =
        |key: &'static str| -> Option<Date> { given(key).and_then(|v| problems.check(parse_date_field(v, key))) };
    let (due, started, finished) = (date("due"), date("started"), date("finished"));
    if problems.0.iter().any(|(severity, _)| *severity == Severity::Error) {
        return None;
    }
    let handles = |names: Vec<String>| names.into_iter().map(Handle::new).collect();
    Some(Record {
        id: ItemId::new(id?),
        title: title?,
        kind: Kind::parse(&kind?)?,
        status: Status::parse(&status?)?,
        parent: parent.map(ItemId::new),
        labels,
        requires,
        waits,
        duplicate: duplicate.map(ItemId::new),
        impact: impact.as_deref().and_then(Impact::parse),
        estimate,
        due,
        started,
        finished,
        owner: owner.map(Handle::new),
        assignees: handles(assignees),
        watchers: handles(watchers),
        teams,
        mentions: people::mentions(body),
    })
}

fn check_record(item: &Record, body: &str, ids: &Ids, problems: &mut Problems) {
    for label in &item.labels {
        if let Some(why) = label_problem(label) {
            problems.warn(why);
        }
    }
    // As for a label, not errors: the title is there to be read, and is shown with what's hidden in it.
    if let Some(why) = line_problem(&item.title) {
        problems.warn(format!("'title' {why}"));
    } else if item.shown() != item.title {
        problems.warn("'title' has several spaces together: it's shown with one");
    } else if item.title.chars().count() > LONG_TITLE {
        problems.warn(format!(
            "'title' is over {LONG_TITLE} characters; what doesn't fit in a line belongs in the body"
        ));
    } else if let Some(emoji) = emoji_in(&item.title) {
        problems.warn(format!(
            "'title' has an emoji, {emoji}: titles are words, to be typed and searched for"
        ));
    }
    if item.started.is_some() && item.status == Status::Todo {
        problems.warn("has a 'started' date but is todo");
    }
    if item.status == Status::HandedOff {
        let mut slip = |why: &str| problems.0.push((Severity::Slip, why.to_owned()));
        if item.kind != Kind::Task {
            slip("is handed off, and only a task can be");
        } else if item.assignees.is_empty() {
            slip("is handed off, and to nobody: assign it to whoever has it now");
        }
    }
    if item.finished.is_some() && item.is_open() {
        problems.warn(format!("has a 'finished' date but is {}", item.status));
    }
    if item.duplicate.is_some() && item.is_live() {
        problems.warn(format!("has a 'duplicate' but is {}, not dropped", item.status));
    }
    if let (Some(started), Some(finished)) = (item.started, item.finished)
        && finished < started
    {
        problems.warn(format!("finished {finished}, before it started {started}"));
    }
    let mut listed = HashSet::new();
    for r in &item.requires {
        if !ids.is_canonical(r) {
            problems.error(format!("requires entry '{r}' is not an id, like {}", ids.format(0x2A)));
        }
        if !listed.insert(r) {
            problems.error(format!("requires lists {r} twice"));
        }
    }
    let masked = mask_fences(body);
    let expected = format!("# {}: {}", item.id, item.title);
    if masked.lines().find(|l| l.starts_with("# ")) != Some(expected.as_str()) {
        problems.warn(format!("first heading should be '{expected}'"));
    }
    if let Err(why) = check_requires_line(item, body, ids) {
        problems.error(why);
    }
    if item.is_decision()
        && item.status == Status::Done
        && section_of(body, "Outcome").is_none_or(|o| o.trim().is_empty())
    {
        problems.error("decided, but '## Outcome' is empty; it should say what was decided");
    }
}

/// Whether a list item is the one that says what its item requires.
pub(crate) fn is_requires_line(line: &str) -> bool {
    line.strip_prefix(['-', '*'])
        .is_some_and(|rest| rest.trim_start().starts_with("Requires:"))
}

/// The `- Requires:` line under `## Links` says what `requires` does.
fn check_requires_line(item: &Record, body: &str, ids: &Ids) -> Result<(), String> {
    let lines: Vec<String> = list_items(section_of(body, "Links").unwrap_or_default())
        .into_iter()
        .filter(|l| is_requires_line(l))
        .collect();
    let line = match lines.as_slice() {
        [] => None,
        [line] => Some(line),
        _ => return Err("more than one '- Requires:' line under '## Links'".to_owned()),
    };
    let linked: Vec<ItemId> = line
        .map(|l| ids.links(l).into_iter().map(|(_, id)| id).collect())
        .unwrap_or_default();
    let beyond = |these: &[ItemId], those: &[ItemId]| {
        let those: HashSet<&ItemId> = those.iter().collect();
        let mut out: Vec<&str> = these
            .iter()
            .filter(|i| !those.contains(i))
            .map(ItemId::as_str)
            .collect();
        out.sort_unstable();
        out.dedup();
        out.join(", ")
    };
    let (missing, extra) = (beyond(&item.requires, &linked), beyond(&linked, &item.requires));
    if missing.is_empty() && extra.is_empty() {
        return Ok(());
    }
    if item.requires.is_empty() {
        return Err("has a '- Requires:' line but no 'requires' field".to_owned());
    }
    if line.is_none() {
        return Err("'requires' is set but '## Links' has no '- Requires:' line".to_owned());
    }
    let detail = [("missing", missing), ("not in 'requires':", extra)];
    let detail = text::join(
        detail
            .iter()
            .filter(|(_, ids)| !ids.is_empty())
            .map(|(what, ids)| format!("{what} {ids}")),
        "; ",
    );
    Err(format!("'- Requires:' line does not match 'requires' ({detail})"))
}

/// The text under `## heading`, up to the next heading of level 1 or 2.
pub fn section_of<'b>(body: &'b str, heading: &str) -> Option<&'b str> {
    let masked = mask_fences(body); // the same length, so places in it are places in the body
    let mut at = 0;
    let mut start = None;
    for line in masked.split_inclusive('\n') {
        match start {
            None if line.strip_prefix("## ").is_some_and(|h| h.trim_end() == heading) => {
                start = Some(at + line.trim_end_matches('\n').len())
            }
            Some(start) if line.starts_with("# ") || line.starts_with("## ") => {
                return Some(text::slice(body, start, at));
            }
            _ => {}
        }
        at += line.len();
    }
    start.map(|start| text::slice_from(body, start))
}

/// What someone wrote in a body: without its title and its `- Requires:` line, which only repeat its fields,
/// and without sections that hold nothing.
pub fn words_of(body: &str) -> String {
    let masked = mask_fences(body);
    let mut out: Vec<&str> = Vec::new();
    // Where a section starts that has held nothing so far.
    let mut empty: Option<usize> = None;
    let (mut titled, mut in_requires) = (false, false);
    for (line, seen) in body.lines().zip(masked.lines()) {
        in_requires = is_requires_line(seen) || in_requires && seen.starts_with([' ', '\t']) && !seen.trim().is_empty();
        if in_requires {
            continue;
        }
        if !titled && seen.starts_with("# ") {
            titled = true;
            continue;
        }
        if seen.starts_with("## ") {
            out.truncate(empty.unwrap_or(out.len()));
            empty = Some(out.len());
        } else if !line.trim().is_empty() {
            empty = None;
        }
        out.push(line);
    }
    out.truncate(empty.unwrap_or(out.len()));
    let first = out.iter().take_while(|l| l.trim().is_empty()).count();
    text::join(out.iter().skip(first), "\n").trim_end().to_owned()
}

/// Top-level list items in `text`, each with its indented continuation lines joined on: a long item
/// wraps onto indented lines, and those are still part of it.
fn list_items(text: &str) -> Vec<String> {
    let mut items: Vec<String> = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        match items.last_mut() {
            Some(last) if line.starts_with([' ', '\t']) => {
                last.push(' ');
                last.push_str(line.trim());
            }
            // An item, or a paragraph between items: kept apart, so it never joins one.
            _ => items.push(line.to_owned()),
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_leave_out_what_only_repeats_the_fields() {
        for (body, want) in [
            (
                "# T1: A\n\nWhy.\n\n## Done when\n\n## Notes\n\n- One.\n",
                "Why.\n\n## Notes\n\n- One.",
            ),
            ("# T1: A\n\n## Links\n\n- Requires: [T2](x),\n  [T3](y)\n", ""),
            (
                "# T1: A\n\n## Links\n\n- Requires: [T2](x)\n- See: z\n",
                "## Links\n\n- See: z",
            ),
            (
                "# T1: A\n\n```\n# T1: B\n## C\n- Requires: D\n```\n",
                "```\n# T1: B\n## C\n- Requires: D\n```",
            ),
            ("# T1: A\n\n    code\n", "    code"),
            ("# T1: A\n", ""),
        ] {
            assert_eq!(words_of(body), want, "{body}");
        }
    }

    fn facts(text: &str) -> Facts {
        read_facts(text.as_bytes(), "T00001-a.md", &Ids::new("T"))
    }

    fn told(text: &str) -> Vec<String> {
        facts(text).problems.into_iter().map(|(_, m)| m).collect()
    }

    const GOOD: &str = "---\nid: T00001\ntitle: A\nkind: task\nstatus: todo\n---\n\n# T00001: A\n";

    #[test]
    fn a_good_file_has_nothing_wrong() {
        assert!(told(GOOD).is_empty());
        assert!(told(&GOOD.replace('\n', "\r\n")).is_empty());
        assert!(told(&format!("\u{feff}{GOOD}")).is_empty());
    }

    #[test]
    fn every_bad_value_is_told_at_once() {
        let text = "---\nid: [12]\ntitle: ''\nkind: thing\nlabels: a\nestimate: 3d\ndue: soon\nextra: 1\n---\n";
        let want = [
            "unknown field 'extra'; a newer hark may know it",
            "missing field 'status'",
            "'id' must be text, not a list or a mapping",
            "'title' is empty",
            "'labels' must be a list, like [a, b]",
            "kind 'thing' is not one of task, milestone, decision",
            "'estimate' must be a mapping, like {total: 3d, remaining: 1d4h}",
            "'due' must be a date like 2027-02-26, not 'soon'",
        ];
        assert_eq!(told(text), want);
    }

    #[test]
    fn the_requires_line_says_what_requires_does() {
        let with = |requires: &str, links: &str| {
            told(
                &GOOD
                    .replace("---\n\n", &format!("requires: {requires}\n---\n\n"))
                    .replace("todo\nrequires: []\n", "todo\n")
                    .replace("A\n", &format!("A\n{links}"))
                    .replacen(&format!("A\n{links}"), "A\n", 1),
            )
        };
        assert_eq!(
            with("[T00002]", ""),
            ["'requires' is set but '## Links' has no '- Requires:' line"]
        );
        assert!(with("[T00002]", "\n## Links\n\n- Requires: see\n  [x](T00002-b.md)\n").is_empty());
        assert_eq!(
            with("[T00002]", "\n## Links\n\n- Requires: [x](T00003-b.md)\n"),
            ["'- Requires:' line does not match 'requires' (missing T00002; not in 'requires': T00003)"]
        );
    }

    #[test]
    fn sections_end_at_the_next_heading_and_skip_code() {
        let body = "## A\nx\n```\n## B\n```\n### C\n## B  \ny\n# D\n";
        assert_eq!(section_of(body, "A"), Some("\nx\n```\n## B\n```\n### C\n"));
        assert_eq!(section_of(body, "B"), Some("\ny\n"));
    }
}
