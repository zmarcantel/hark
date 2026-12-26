//! A report in each of its forms. All but the JSON are templates, and a project may have its own in place of ours.
//!
//! A template may have come with someone else's plan. It's given the report and how that looks, and there's nothing in
//! it to read a file or run a program with. One that goes on for ever, or writes without end, is given up on.

use std::{
    error::Error,
    io::{self, Write},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use jiff::civil::Date;
use strum::{EnumIter, EnumString, IntoStaticStr};
use tera::{Context, Kwargs, State, Tera, TeraResult, Value};
use thiserror::Error;

use super::{Look, Report};
use crate::{
    format::characters::one_run,
    plan::Plan,
    templates::{self, REPORTS},
    text,
};

const PAGE: &str = include_str!("report.html");
const MARKDOWN: &str = include_str!("report.md");
const TABLE: &str = include_str!("report.csv");

/// How long drawing one may take, and how much it may come to: far more than the largest plan needs.
const LONGEST: Duration = Duration::from_secs(10);
const LARGEST: usize = 256 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumIter, EnumString, IntoStaticStr)]
#[strum(serialize_all = "lowercase")]
pub enum Form {
    Html,
    Md,
    Csv,
    Json,
}

#[derive(Debug, Error)]
pub enum ReportError {
    /// Tera says where in the template, and what's wrong there.
    #[error("{0}")]
    Template(String),
    #[error("can't write the report as JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}: it was still going after {seconds} seconds, so hark gave up on it", seconds = .1.as_secs())]
    TooLong(String, Duration),
    #[error("{0}: hark couldn't draw it")]
    Failed(String),
    #[error("no template {0} in .plan/{REPORTS}/: {there}", there = if .1.is_empty() {
        "there are none".to_owned()
    } else {
        format!("there are {}", .1.join(", "))
    })]
    NoTemplate(String, Vec<String>),
    #[error("{0}: {1}")]
    Unread(String, String),
    #[error("JSON has all there is, and is made without a template: use html, md, or csv")]
    NotForJson,
}

/// What to draw one with, in place of ours.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    /// What to call it when something in it is wrong.
    pub name: String,
    pub text: String,
}

impl Template {
    /// One of the plan's own.
    pub fn named(plan: &Plan, name: &str, form: Form) -> Result<Template, ReportError> {
        let file = format!("{name}.{}", form.word());
        let there = || ReportError::NoTemplate(file.clone(), templates::for_reports(&*plan.storage));
        if form == Form::Json {
            return Err(ReportError::NotForJson);
        }
        // Nothing but a name, as it's made into a path inside the plan.
        if name.is_empty() || templates::is_path(name) {
            return Err(there());
        }
        let place = format!("{REPORTS}/{file}");
        let name = format!(".plan/{place}");
        match templates::read(&*plan.storage, &place).ok_or_else(there)? {
            Ok(text) => Ok(Template { name, text }),
            Err(why) => Err(ReportError::Unread(name, why)),
        }
    }
}

impl Form {
    fn word(self) -> &'static str {
        self.into()
    }

    /// The name and the text of our template for it.
    fn ours(self) -> Option<(&'static str, &'static str)> {
        match self {
            Form::Html => Some(("report.html", PAGE)),
            Form::Md => Some(("report.md", MARKDOWN)),
            Form::Csv => Some(("report.csv", TABLE)),
            Form::Json => None,
        }
    }

    /// Our template, to begin one from.
    pub fn template(self) -> Option<&'static str> {
        self.ours().map(|(_, text)| text)
    }
}

impl From<tera::Error> for ReportError {
    fn from(error: tera::Error) -> ReportError {
        let mut said = error.to_string();
        let mut under = error.source();
        while let Some(why) = under {
            said.push_str(&format!(": {why}"));
            under = why.source();
        }
        ReportError::Template(said.strip_prefix("error: ").unwrap_or(&said).to_owned())
    }
}

pub fn draw(report: &Report, look: &Look, form: Form, template: Option<&Template>) -> Result<String, ReportError> {
    let Some((name, _)) = form.ours() else {
        return match template {
            Some(_) => Err(ReportError::NotForJson),
            None => Ok(serde_json::to_string_pretty(report)? + "\n"),
        };
    };
    let said = fill(report, look, form, template.cloned(), LONGEST).map_err(|error| match error {
        // Tera tells of the template that it's in, but not in all that it says.
        ReportError::Template(why) => {
            let name = template.map_or(name, |t| &t.name);
            ReportError::Template(if why.contains(name) {
                why
            } else {
                format!("{name}: {why}")
            })
        }
        other => other,
    })?;
    let said = said.trim_end();
    Ok(match form {
        // With the mark that Excel needs to read anything but English right, and lines that end as it has them.
        Form::Csv => {
            let said = said
                .trim_start_matches('\u{feff}')
                .replace("\r\n", "\n")
                .replace('\n', "\r\n");
            format!("\u{feff}{said}\r\n")
        }
        _ => format!("{said}\n"),
    })
}

/// A template with the report in it, drawn on a thread of its own, so that it can be left if it goes on too long.
fn fill(
    report: &Report,
    look: &Look,
    form: Form,
    own: Option<Template>,
    longest: Duration,
) -> Result<String, ReportError> {
    let mut context = Context::from_serialize(report)?;
    context.insert("logo", &look.logo);
    context.insert("colors", &look.colors);
    let called = own.as_ref().map_or_else(|| "report".to_owned(), |t| t.name.clone());
    within(called, context, report.day, form, own, longest)
}

fn within(
    called: String,
    context: Context,
    today: Date,
    form: Form,
    own: Option<Template>,
    longest: Duration,
) -> Result<String, ReportError> {
    let failed = |_| ReportError::Failed(called.clone());
    let until = Instant::now() + longest;
    let (done, drawn) = mpsc::channel();
    let work = move || done.send(render(&context, today, form, own.as_ref(), until));
    thread::Builder::new()
        .name("report".to_owned())
        .spawn(work)
        .map_err(failed)?;
    match drawn.recv_timeout(longest) {
        Ok(said) => said,
        Err(mpsc::RecvTimeoutError::Timeout) => Err(ReportError::TooLong(called, longest)),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(ReportError::Failed(called)),
    }
}

/// Everything put in a page is escaped as HTML, and in Markdown as that. In a CSV, `cell` does it.
fn render(
    context: &Context,
    today: Date,
    form: Form,
    own: Option<&Template>,
    until: Instant,
) -> Result<String, ReportError> {
    let mut tera = Tera::new();
    match form {
        // Whatever a template is called.
        Form::Html | Form::Md => tera.autoescape_on([""]),
        Form::Csv | Form::Json => tera.autoescape_on(Vec::<&str>::new()),
    }
    if form == Form::Md {
        tera.set_escape_fn(escape_markdown);
    }
    tera.register_filter("day", move |said: &str, how: Kwargs, _: &State| -> TeraResult<String> {
        Ok(day(said, today, how.get("full")?.unwrap_or_default()))
    });
    tera.register_filter("cell", |said: Value, _: Kwargs, _: &State| {
        cell_of(&said).map(|s| cell(&s))
    });
    let mut name = "report";
    if let Some((ours, text)) = form.ours() {
        tera.add_raw_template(ours, text)?;
        name = ours;
    }
    if let Some(own) = own {
        tera.add_raw_template(&own.name, &own.text)?;
        name = &own.name;
    }
    let mut out = Page {
        said: Vec::new(),
        until,
    };
    tera.render_to(name, context, &mut out)?;
    String::from_utf8(out.said).map_err(|e| ReportError::Template(e.to_string()))
}

/// What's drawn so far, which can't go on for ever.
struct Page {
    said: Vec<u8>,
    until: Instant,
}

impl Write for Page {
    fn write(&mut self, more: &[u8]) -> io::Result<usize> {
        if self.said.len() + more.len() > LARGEST {
            return Err(io::Error::other("it writes too much for a report"));
        }
        if Instant::now() > self.until {
            return Err(io::Error::other("it takes too long"));
        }
        self.said.extend_from_slice(more);
        Ok(more.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A day as people write it, with the year if it's another than the report's, or it's asked for in full. What isn't a
/// day is as it was, as a report may be compared with a tag.
pub(super) fn day(said: &str, today: Date, in_full: bool) -> String {
    match said.parse::<Date>() {
        Ok(day) if in_full => day.strftime("%B %-d, %Y").to_string(),
        Ok(day) if day.year() == today.year() => day.strftime("%b %-d").to_string(),
        Ok(day) => day.strftime("%b %-d, %Y").to_string(),
        Err(_) => said.to_owned(),
    }
}

/// So that nothing in it is taken for Markdown, or for HTML, or ends the row of a table.
fn escape_markdown(said: &str, out: &mut dyn Write) -> io::Result<()> {
    let said = one_run(said);
    // What would make a list of it, at the start.
    let digits = said.bytes().take_while(u8::is_ascii_digit).count();
    let mark = said.as_bytes().get(digits);
    let is_list = if digits == 0 {
        matches!(mark, Some(b'-' | b'+'))
    } else {
        matches!(mark, Some(b'.' | b')'))
    };
    for (at, c) in said.char_indices() {
        if "\\`*_[]<>|#&~$".contains(c) || is_list && at == digits {
            out.write_all(b"\\")?;
        }
        write!(out, "{c}")?;
    }
    Ok(())
}

/// What a value is in a cell: nothing for what isn't there, and `yes` for what's so.
fn cell_of(value: &Value) -> TeraResult<String> {
    if value.is_undefined() {
        return Err(tera::Error::message("there's no such field"));
    }
    if value.is_none() {
        return Ok(String::new());
    }
    if let Some(so) = value.as_bool() {
        return Ok(if so { "yes" } else { "" }.to_owned());
    }
    if let Some(all) = value.as_array() {
        let all = all.iter().map(cell_of).collect::<TeraResult<Vec<String>>>()?;
        return Ok(text::join(all, ", "));
    }
    if value.as_map().is_some() {
        return Err(tera::Error::message(
            "a cell can't hold a whole object: name one of its fields",
        ));
    }
    Ok(value.to_string())
}

/// One cell, in quotes if it needs them. What a spreadsheet would run as a formula is only text, with an apostrophe
/// before it: a title may come from anyone.
fn cell(said: &str) -> String {
    let is_formula = said.starts_with(['=', '+', '-', '@', '\t', '\r']);
    let said = if is_formula {
        format!("'{said}")
    } else {
        said.to_owned()
    };
    if said.contains([',', '"', '\n', '\r', '\'']) {
        format!("\"{}\"", said.replace('"', "\"\""))
    } else {
        said
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_says_what_the_title_does() {
        assert_eq!(cell("Plain"), "Plain");
        assert_eq!(cell("One, \"two\""), "\"One, \"\"two\"\"\"");
        assert_eq!(cell("=HYPERLINK(1)"), "\"'=HYPERLINK(1)\"");
        assert_eq!(cell("-1"), "\"'-1\"");
        assert_eq!(cell("a-1"), "a-1");
    }

    /// However long it would take, hark goes on. One that nests too deep, or takes all the memory, can still end it.
    #[test]
    fn one_that_never_ends_is_given_up_on() {
        let drawn = |text: &str| {
            let context = Context::from_serialize(&serde_json::json!({})).unwrap();
            let own = Template {
                name: "x.md".to_owned(),
                text: text.to_owned(),
            };
            let day = "2027-01-01".parse().unwrap();
            within(
                "x.md".to_owned(),
                context,
                day,
                Form::Md,
                Some(own),
                Duration::from_millis(300),
            )
        };
        let round = "{% for a in range(end=99999) %}{% for b in range(end=99999) %}";
        let end = "{% endfor %}{% endfor %}";
        let began = Instant::now();
        assert!(matches!(drawn(&format!("{round}{end}")), Err(ReportError::TooLong(..))));
        assert!(began.elapsed() < Duration::from_secs(5));
        assert!(drawn(&format!("{round}x{end}")).is_err());
        assert_eq!(drawn("fine").unwrap(), "fine");
    }

    #[test]
    fn nothing_in_a_title_is_markdown() {
        let said = |s: &str| {
            let mut out = Vec::new();
            escape_markdown(s, &mut out).unwrap();
            String::from_utf8(out).unwrap()
        };
        assert_eq!(said("a|b <i> *c*"), "a\\|b \\<i\\> \\*c\\*");
        assert_eq!(said("1. One"), "1\\. One");
        assert_eq!(said("- One"), "\\- One");
        assert_eq!(said("2027-01-01 in-progress 1.5"), "2027-01-01 in-progress 1.5");
        assert_eq!(said("a\nb"), "a b");
    }
}
