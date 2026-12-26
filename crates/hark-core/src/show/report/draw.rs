//! A report in each of its forms. The page and the Markdown are templates; the CSV is written here, so that a comma or a
//! quote in a title is right.

use std::{error::Error, io, io::Write};

use jiff::civil::Date;
use strum::{EnumIter, EnumString, IntoStaticStr};
use tera::{Context, Kwargs, State, Tera, TeraResult};
use thiserror::Error;

use super::{Listed, Report};
use crate::{format::characters::one_run, text};

const PAGE: &str = include_str!("report.html");
const MARKDOWN: &str = include_str!("report.md");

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
}

impl From<tera::Error> for ReportError {
    fn from(error: tera::Error) -> ReportError {
        let mut said = error.to_string();
        let mut under = error.source();
        while let Some(why) = under {
            said.push_str(&format!(": {why}"));
            under = why.source();
        }
        ReportError::Template(said)
    }
}

pub fn draw(report: &Report, form: Form) -> Result<String, ReportError> {
    match form {
        Form::Html => fill("report.html", PAGE, report),
        Form::Md => fill("report.md", MARKDOWN, report),
        Form::Csv => Ok(csv(report)),
        Form::Json => Ok(serde_json::to_string_pretty(report)? + "\n"),
    }
}

/// A template, with the report in it. Everything put in a page is escaped as HTML, and in Markdown as that.
fn fill(name: &'static str, template: &str, report: &Report) -> Result<String, ReportError> {
    let mut tera = Tera::new();
    tera.autoescape_on([".html", ".md"]);
    if name.ends_with(".md") {
        tera.set_escape_fn(escape_markdown);
    }
    let today = report.day;
    tera.register_filter("day", move |said: &str, how: Kwargs, _: &State| -> TeraResult<String> {
        Ok(day(said, today, how.get("full")?.unwrap_or_default()))
    });
    tera.add_raw_template(name, template)?;
    let said = tera.render(name, &Context::from_serialize(report)?)?;
    Ok(said.trim_end().to_owned() + "\n")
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

/// A row for each item. It begins with the mark that Excel needs to read anything but English right.
fn csv(report: &Report) -> String {
    let mut out = "\u{feff}".to_owned();
    let mut head = vec![
        "Id",
        "Title",
        "Kind",
        "Status",
        "Milestone",
        "Due",
        "Likely",
        "Late",
        "Started",
        "Finished",
    ];
    if report.people {
        head.extend(["Owner", "Assignees"]);
    }
    row(&mut out, head);
    for item in &report.items {
        let Listed {
            id,
            title,
            kind,
            status,
            milestone,
            due,
            likely,
            late,
            started,
            finished,
            owner,
            assignees,
        } = item;
        let day = |d: &Option<Date>| d.map(|d| d.to_string()).unwrap_or_default();
        let mut cells = vec![
            id.to_string(),
            title.clone(),
            kind.to_string(),
            status.to_string(),
            milestone.clone().unwrap_or_default(),
            day(due),
            day(likely),
            if *late { "yes" } else { "" }.to_owned(),
            day(started),
            day(finished),
        ];
        if report.people {
            cells.extend([owner.clone().unwrap_or_default(), assignees.join(", ")]);
        }
        row(&mut out, cells.iter().map(String::as_str));
    }
    out
}

fn row<'c>(out: &mut String, cells: impl IntoIterator<Item = &'c str>) {
    let cells = cells.into_iter().map(cell);
    out.push_str(&text::join(cells, ","));
    out.push_str("\r\n");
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
