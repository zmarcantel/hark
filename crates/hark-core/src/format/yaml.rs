//! Reading YAML. The syntax is saphyr-parser's business; what's refused is decided here.
//!
//! YAML's own rules for what a plain word means are left out, since they change what people write: `no` would be
//! false, `007` seven, and `1:30` ninety. A value is the text that was written, and what asks for a date, a number
//! or a switch reads it as one. Only `null`, `~` and nothing at all are nothing.

use std::{borrow::Cow, collections::HashSet, fmt};

use saphyr_parser::{Event, Parser, ScalarStyle, Span, Tag};
use thiserror::Error;

use crate::format::characters::is_line_end;

/// How deep collections may nest, so that reading or dropping one never runs out of stack.
const DEEPEST: usize = 100;
/// How much a document may grow to through its aliases: a short one can otherwise fill memory.
const MOST_NODES: usize = 200_000;

/// Why a document couldn't be read, and where.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{problem} (line {line}, column {column})")]
pub struct YamlError {
    pub problem: String,
    pub line: usize,
    pub column: usize,
}

/// A value as it was written. Numbers and switches are only made of settings, by what each one is.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i128),
    Float(f64),
    Str(String),
    List(Vec<Value>),
    Map(Map),
}

impl Value {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    pub(crate) fn as_map(&self) -> Option<&Map> {
        match self {
            Value::Map(m) => Some(m),
            _ => None,
        }
    }

    /// The strings in a list of nothing else.
    pub(crate) fn as_strings(&self) -> Option<Vec<&str>> {
        match self {
            Value::List(items) => items.iter().map(Value::as_str).collect(),
            _ => None,
        }
    }

    /// A mapping, where nothing at all is one with nothing in it.
    pub(crate) fn to_map(&self) -> Option<Map> {
        match self {
            Value::Null => Some(Map::default()),
            Value::Map(map) => Some(map.clone()),
            _ => None,
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Null => f.write_str("null"),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Int(n) => write!(f, "{n}"),
            Value::Float(x) => write!(f, "{x:?}"),
            Value::Str(s) => f.write_str(s),
            Value::List(items) => {
                f.write_str("[")?;
                for (n, item) in items.iter().enumerate() {
                    write!(f, "{}{item}", if n > 0 { ", " } else { "" })?;
                }
                f.write_str("]")
            }
            Value::Map(m) => {
                f.write_str("{")?;
                for (n, (key, value)) in m.0.iter().enumerate() {
                    write!(f, "{}{key}: {value}", if n > 0 { ", " } else { "" })?;
                }
                f.write_str("}")
            }
        }
    }
}

/// A mapping, in the order it was written. No key is in it twice.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Map(Vec<(Value, Value)>);

impl Map {
    /// The value of a key, given as text or as a field of an item's front matter.
    pub fn get(&self, key: impl AsRef<str>) -> Option<&Value> {
        let key = key.as_ref();
        self.0.iter().find(|(k, _)| k.as_str() == Some(key)).map(|(_, v)| v)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&Value, &Value)> {
        self.0.iter().map(|(k, v)| (k, v))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The keys as text, those that aren't in `known`, sorted.
    pub(crate) fn unknown_keys(&self, known: &[&str]) -> Vec<String> {
        let mut out: Vec<String> = self
            .0
            .iter()
            .map(|(k, _)| k.to_string())
            .filter(|k| !known.contains(&k.as_str()))
            .collect();
        out.sort();
        out.dedup();
        out
    }
}

/// The one document in `text`; null if it's empty.
pub fn load(text: &str) -> Result<Value, YamlError> {
    // A file with one of these in it isn't text.
    let mut line = 1;
    let mut column = 1;
    for c in text.chars() {
        if c == '\n' {
            line += 1;
            column = 0;
        } else if c.is_control() && !matches!(c, '\t' | '\r' | '\u{85}') {
            let problem = format!("control characters are not allowed: U+{:04X}", u32::from(c));
            return Err(YamlError { problem, line, column });
        }
        column += 1;
    }
    Loader {
        parser: Parser::new_from_str(text),
        nodes: 0,
    }
    .document()
}

struct Loader<'t> {
    parser: Parser<'t, saphyr_parser::StrInput<'t>>,
    nodes: usize,
}

fn at<T>(span: &Span, problem: impl Into<String>) -> Result<T, YamlError> {
    Err(YamlError {
        problem: problem.into(),
        line: span.start.line(),
        column: span.start.col() + 1,
    })
}

impl<'t> Loader<'t> {
    fn next(&mut self) -> Result<(Event<'t>, Span), YamlError> {
        match self.parser.next_event() {
            Some(Ok(found)) => Ok(found),
            Some(Err(e)) => Err(YamlError {
                problem: e.info().to_owned(),
                line: e.marker().line(),
                column: e.marker().col() + 1,
            }),
            None => Ok((Event::StreamEnd, Span::default())),
        }
    }

    fn document(mut self) -> Result<Value, YamlError> {
        let mut found = None;
        loop {
            let (event, span) = self.next()?;
            match event {
                Event::StreamEnd => return Ok(found.unwrap_or(Value::Null)),
                Event::StreamStart | Event::DocumentStart(_) | Event::DocumentEnd | Event::Nothing => {}
                _ if found.is_some() => {
                    return at(&span, "expected a single document, but found another");
                }
                event => found = Some(self.node(event, &span, 0)?),
            }
        }
    }

    fn node(&mut self, event: Event<'t>, span: &Span, depth: usize) -> Result<Value, YamlError> {
        self.nodes += 1;
        if depth > DEEPEST || self.nodes > MOST_NODES {
            return at(span, "too much nested in one document");
        }
        // One small file of references can stand for gigabytes, and an edit can't tell where it would land.
        let anchored = match &event {
            Event::Alias(_) => {
                return at(
                    span,
                    "a reference (*name) can't be used in a plan: write out what it stands for",
                );
            }
            Event::Scalar(_, _, anchor, _) | Event::SequenceStart(anchor, _) | Event::MappingStart(anchor, _) => {
                *anchor != 0
            }
            _ => false,
        };
        if anchored {
            return at(
                span,
                "a name for references (&name) can't be used in a plan: leave it out",
            );
        }
        match event {
            Event::Scalar(text, style, _, tag) => scalar(text, style, tag.as_deref(), span),
            Event::SequenceStart(_, tag) => {
                collection_tag(tag.as_deref(), "seq", span)?;
                let mut items = Vec::new();
                loop {
                    let (event, span) = self.next()?;
                    if event == Event::SequenceEnd {
                        return Ok(Value::List(items));
                    }
                    items.push(self.node(event, &span, depth + 1)?);
                }
            }
            Event::MappingStart(_, tag) => {
                collection_tag(tag.as_deref(), "map", span)?;
                self.mapping(depth)
            }
            _ => at(span, "expected a value"),
        }
    }

    fn mapping(&mut self, depth: usize) -> Result<Value, YamlError> {
        let mut map = Map::default();
        let mut given = HashSet::new();
        loop {
            let (event, span) = self.next()?;
            if event == Event::MappingEnd {
                return Ok(Value::Map(map));
            }
            // YAML forbids a key broken over lines, but for one after a `?`, and the parser joins it.
            if matches!(&event, Event::Scalar(text, ScalarStyle::Plain, ..) if span.end.line() > span.start.line() && text.contains(' '))
            {
                return at(&span, "a key must be on one line");
            }
            let key = self.node(event, &span, depth + 1)?;
            if matches!(key, Value::List(_) | Value::Map(_)) {
                return at(&span, "a key must be a plain value, not a list or a mapping");
            }
            if !given.insert(key.to_string()) {
                return at(&span, format!("{key} is given twice"));
            }
            let (event, span) = self.next()?;
            let value = self.node(event, &span, depth + 1)?;
            map.0.push((key, value));
        }
    }
}

fn collection_tag(tag: Option<&Tag>, kind: &str, span: &Span) -> Result<(), YamlError> {
    match tag {
        Some(tag) if !(tag.is_yaml_core_schema() && tag.suffix == kind) && tag.suffix != "!" => {
            at(span, format!("can't read a {tag} here"))
        }
        _ => Ok(()),
    }
}

fn scalar(text: Cow<'_, str>, style: ScalarStyle, tag: Option<&Tag>, span: &Span) -> Result<Value, YamlError> {
    let nothing = || style == ScalarStyle::Plain && matches!(&*text, "" | "~" | "null" | "Null" | "NULL");
    match tag {
        None if nothing() => Ok(Value::Null),
        Some(tag) if !matches!(tag.suffix.as_str(), "str" | "!") => at(span, format!("can't read a {tag} here")),
        _ => Ok(Value::Str(text.into_owned())),
    }
}

/// Whether another program that reads YAML could take this for a number, a date, a switch or nothing.
fn looks_typed(text: &str) -> bool {
    let word = ["null", "~", "true", "false", "yes", "no", "on", "off", "y", "n"]
        .iter()
        .any(|w| text.eq_ignore_ascii_case(w));
    let unsigned = text.trim_start_matches(['-', '+', '.']);
    let based = ["0x", "0o", "0b"].iter().any(|b| unsigned.starts_with(b));
    let number = |c: char| c.is_ascii_digit() || matches!(c, '_' | '.' | ':' | '-' | '+' | 'e' | 'E' | 'T' | 'Z' | ' ');
    let not_one = ["inf", "nan"].iter().any(|w| unsigned.eq_ignore_ascii_case(w));
    word || not_one || based || unsigned.starts_with(|c: char| c.is_ascii_digit()) && unsigned.chars().all(number)
}

/// A value as one line of YAML, quoted only where it would be read as something else, here or by another program.
/// `in_list` is for an entry of `[a, b]`, where a comma or a bracket would end it.
pub(crate) fn render_str(text: &str, in_list: bool) -> String {
    let simple = text.starts_with(|c: char| c.is_alphanumeric() || c == '_')
        && !text.ends_with([' ', ':'])
        && !text.contains(": ")
        && !text.contains(" #")
        && !(in_list && text.contains([',', '[', ']', '{', '}', ':']))
        && !text.contains(|c: char| c.is_control() || is_line_end(c));
    if simple && !looks_typed(text) {
        return text.to_owned();
    }
    let mut out = String::from('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => out.push_str(&format!("\\x{:02x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A value on one line, to be read back as it is.
pub(crate) fn render(value: &Value) -> String {
    match value {
        Value::Str(text) => render_str(text, true),
        Value::List(items) => format!("[{}]", crate::text::join(items.iter().map(render), ", ")),
        Value::Map(map) => {
            let each = map
                .iter()
                .map(|(key, value)| format!("{}: {}", render(key), render(value)));
            format!("{{{}}}", crate::text::join(each, ", "))
        }
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn one(text: &str) -> Value {
        load(text).unwrap()
    }

    #[test]
    fn a_value_is_what_was_written() {
        for text in [
            "yes",
            "No",
            "on",
            "010",
            "0x1F",
            "1_000",
            "-12",
            "1:30",
            "1.50",
            "1e5",
            ".5",
            "2027-02-26",
            "2027-02-26 10:00:00",
        ] {
            assert_eq!(one(text), Value::Str(text.into()));
            assert_eq!(one(&format!("'{text}'")), one(text));
            let written = render_str(text, false);
            assert!(
                written.starts_with('"') && one(&written) == one(text),
                "another program would misread {written}"
            );
        }
        for text in ["", "~", "null"] {
            assert_eq!(one(text), Value::Null);
            assert_eq!(one(&format!("'{text}'")), Value::Str(text.into()));
        }
    }

    #[test]
    fn only_what_needs_quotes_has_them() {
        for text in [
            "Don't stop",
            "C# thing",
            "Äpfel",
            "a:b",
            "Say \"hi\"",
            "2d",
            "1.2.x",
            "f(x) [draft]",
            "T00004",
            "nobody",
            "R&D",
        ] {
            assert_eq!(render_str(text, false), text);
            assert_eq!(
                one(&format!("k: {text}")).as_map().unwrap().get("k"),
                Some(&Value::Str(text.into()))
            );
        }
        for text in [
            "a: b",
            "a:",
            "a #b",
            "#a",
            "- a",
            "[a",
            "'a'",
            "@a",
            "`a",
            "%a",
            "&a",
            "!a",
            " a",
            "a ",
            "",
            "a\nb",
            "a\u{2028}b",
        ] {
            let written = render_str(text, false);
            assert!(
                written.starts_with('"')
                    && one(&format!("k: {written}")).as_map().unwrap().get("k") == Some(&Value::Str(text.into())),
                "{written}"
            );
        }
        for text in ["a,b", "a]", "{a", "a:b"] {
            assert_eq!(
                one(&format!("[{}]", render_str(text, true))),
                Value::List(vec![Value::Str(text.into())])
            );
        }
    }

    #[test]
    fn a_key_given_twice_is_refused() {
        for text in ["{a: 1, a: 2}", "a: 1\nb: 2\n\"a\": 3", "x: {a: 1, a: 1}"] {
            assert_eq!(load(text).unwrap_err().problem, "a is given twice", "{text}");
        }
    }

    #[test]
    fn references_are_refused() {
        for text in ["a: &x 1", "a: &x [1]", "a: &x {b: 1}", "a: &x 1\nb: *x", "<<: *x"] {
            assert!(load(text).is_err(), "{text}");
        }
        assert_eq!(
            load("a: R&D, 2 * 3")
                .unwrap()
                .as_map()
                .unwrap()
                .get("a")
                .unwrap()
                .as_str(),
            Some("R&D, 2 * 3")
        );
    }

    #[test]
    fn a_small_file_cannot_fill_memory() {
        let mut text = String::from("a0: &a0 [x, x, x, x, x, x, x, x, x, x]\n");
        for n in 1..12 {
            let before = vec![format!("*a{}", n - 1); 10].join(", ");
            text += &format!("a{n}: &a{n} [{before}]\n");
        }
        assert!(load(&text).is_err());
        assert!(load(&"[".repeat(100_000)).is_err());
        assert!(load("&a [*a]").is_err());
    }

    #[test]
    fn a_key_is_on_one_line() {
        assert!(load("stale_days\n  _days: 7").is_err());
        assert!(load("a: {b\n  c: 1}").is_err());
        for text in ["a b: 1\nc: 2", "a b: \n  1", "a b:\n  - 1\nc d:\n  e f: 2"] {
            assert!(load(text).is_ok(), "{text}");
        }
    }

    #[test]
    fn rendered_text_reads_back() {
        for text in [
            "plain",
            "yes",
            "12",
            "a: b",
            "a, b",
            "",
            " x",
            "2027-02-26",
            "it's",
            "say \"hi\"",
            "a\\b",
            "#x",
            "007",
            "é ü",
            "a\tb",
            "x ",
        ] {
            for in_list in [false, true] {
                let line = if in_list {
                    format!("[{}]", render_str(text, true))
                } else {
                    render_str(text, false)
                };
                let want = Value::Str(text.into());
                assert_eq!(
                    one(&line),
                    if in_list { Value::List(vec![want]) } else { want },
                    "{line}"
                );
            }
        }
    }

    /// However it's reached: deep, or long and flat.
    #[test]
    fn a_document_can_be_only_so_big() {
        let list = |n: usize| format!("[{}]", vec!["a"; n].join(","));
        assert!(load(&list(MOST_NODES - 1)).is_ok());
        assert!(
            load(&list(MOST_NODES))
                .unwrap_err()
                .to_string()
                .contains("too much nested")
        );
    }
}
