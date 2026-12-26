//! `hark report`.

use std::{
    io::{self, IsTerminal},
    path::Path,
};

use hark_core::{
    config::Setting,
    history::forecast,
    plan::Plan,
    show::report::{Asked, Form, ItemOrder, Look, MilestoneOrder, ReportError, Template, draw, report as made},
    templates, text,
};

use crate::{
    CliError, Context, Outcome, Result,
    args::{ReportArgs, ReportFormat},
    edit::read,
    history::write_out,
    item_named,
    show::{matching, read_query},
};

/// What an output file's ending says to write.
const ENDINGS: [(&str, ReportFormat); 6] = [
    ("html", ReportFormat::Html),
    ("htm", ReportFormat::Html),
    ("md", ReportFormat::Md),
    ("markdown", ReportFormat::Md),
    ("csv", ReportFormat::Csv),
    ("json", ReportFormat::Json),
];

fn format_of(path: &Path) -> Result<ReportFormat> {
    let ending = path.extension().map(|e| e.to_string_lossy().to_lowercase());
    let known = ENDINGS.iter().find(|(e, _)| ending.as_deref() == Some(*e));
    known.map(|(_, format)| *format).ok_or_else(|| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        CliError::Said(format!(
            "can't tell what to write from {name}: end it in .html, .md, .csv, or .json, or say which with --format"
        ))
    })
}

fn said(error: impl ToString) -> CliError {
    CliError::Said(error.to_string())
}

pub(super) fn report(c: &mut Context, args: &ReportArgs) -> Result<Outcome> {
    let path = args
        .template
        .as_deref()
        .filter(|t| templates::is_path(t))
        .map(Path::new);
    let format = match (args.format, &args.output) {
        (Some(format), _) => format,
        (None, Some(output)) => format_of(output)?,
        (None, None) => path.map_or(Ok(ReportFormat::Md), format_of)?,
    };
    let form = match format {
        ReportFormat::Html => Form::Html,
        ReportFormat::Md => Form::Md,
        ReportFormat::Csv => Form::Csv,
        ReportFormat::Json => Form::Json,
    };
    if args.print_template {
        let ours = form.template().ok_or(ReportError::NotForJson).map_err(said)?;
        c.out.raw(ours.trim_end())?;
        return Ok(Outcome::Fine);
    }
    let plan = c.valid_plan()?;
    let here: &Plan = &plan;
    let until = args.until.as_deref().map(|to| forecast::until(here, to)).transpose()?;
    let plan = until.as_ref().map_or(here, |u| &u.plan);
    let root = args.item.as_deref().map(|id| item_named(plan, id)).transpose()?;
    let query = read_query(plan, args.query.as_deref())?;
    let wanted = matching(plan, &query, None, |_| true)?;
    // As they are now, even for a report of an earlier point.
    let set = |setting| here.config.text(setting);
    let asked = Asked {
        root,
        since: args.since.as_deref(),
        wanted: &|item| wanted.contains(&item.row),
        is_narrowed: !query.is_everything(),
        people: args.people,
        depth: args.depth.and_then(|n| usize::try_from(n).ok()),
        milestones: args
            .sort_milestones
            .or_else(|| MilestoneOrder::parse(set(Setting::ReportSortMilestones)?))
            .unwrap_or_default(),
        items: args
            .sort_items
            .or_else(|| ItemOrder::parse(set(Setting::ReportSortItems)?))
            .unwrap_or_default(),
    };
    let template = match (&args.template, path) {
        (_, Some(path)) => Some(Template {
            name: format!("{}", Path::new(".").join(path).display()), // which isn't what ours is called
            text: read(path)?,
        }),
        (Some(name), None) => Some(Template::named(here, name, form).map_err(said)?),
        (None, None) => None,
    };
    let look = Look::of(here).map_err(said)?;
    if form == Form::Html {
        look.colors
            .hard_to_read()
            .iter()
            .try_for_each(|why| c.err.warning(why))?;
    }
    let report = made(here, until.as_ref(), &asked)?;
    let data = draw(&report, &look, form, template.as_ref()).map_err(said)?;
    let Some(output) = &args.output else {
        // On a screen, the marks that a spreadsheet needs would only be in the way.
        if form == Form::Csv && !io::stdout().is_terminal() {
            c.out.bytes(data.as_bytes())?;
        } else {
            c.out.raw(
                data.trim_start_matches('\u{feff}')
                    .replace('\r', "")
                    .trim_end_matches('\n'),
            )?;
        }
        return Ok(Outcome::Fine);
    };
    write_out(here, output, data.as_bytes())?;
    let size = text::count(report.items.len(), "item");
    let word: &str = format.into();
    c.out.text(format!("wrote {}: {size}, {word}", output.display()))?;
    Ok(Outcome::Fine)
}
