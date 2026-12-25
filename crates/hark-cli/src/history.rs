//! The commands about git, and the pictures: since, standup, hooks and graph.

use std::{
    io::{self, IsTerminal, Read},
    path::Path,
};

use super::{
    CliError, Context, Outcome, Result,
    args::{
        ForecastArgs, Format, GraphArgs, GraphFormat, HookAction, LIST_SHOWN, ReviewArgs, STANDUP_SHOWN, SinceArgs,
        StandupArgs, UNOWNED_SHOWN,
    },
    item_named,
    show::{after, holds_up, matching, read_query, say_around, say_chosen, shown_teams},
};
use hark_core::{
    NAME,
    change::ops,
    config::Setting,
    format::item::Status,
    git,
    history::forecast::{self, Cause, Done, Effect},
    history::review,
    history::since::{self, Amount},
    history::standup::{Promise, Standup},
    hooks::{self, Event, Marks, Tone, Verdict},
    plan::teamwork::Untaken,
    plan::{Item, schedule},
    show::graph::{CROWDED, Choice, Direction, Graph, Options, Shade, Theme},
    show::render::{Badge, line, line_without, started_on, turn},
    show::style::{Line, Style},
    storage::files,
    text,
};

pub(super) fn since(c: &mut Context, args: &SinceArgs) -> Result<Outcome> {
    let plan = c.plan()?;
    let who = args.who.as_deref().map(|w| ops::person(&plan, w)).transpose()?;
    let tags = args.tags.as_deref().or_else(|| plan.config.text(Setting::Releases));
    let report = since::since(&plan, &args.start, &args.until, tags, who.as_deref())?;
    if args.format == Format::Json {
        c.out.json(&report)?;
        return Ok(Outcome::Fine);
    }
    let amount = match args.cap.limit(LIST_SHOWN, args.format) {
        _ if args.summary => Amount::Summary,
        usize::MAX => Amount::All,
        n => Amount::Lines(n),
    };
    c.out.page(report.as_text(amount).trim_end_matches('\n'))?;
    Ok(Outcome::Fine)
}

pub(super) fn forecast(c: &mut Context, args: &ForecastArgs) -> Result<Outcome> {
    let plan = c.valid_plan()?;
    let item = item_named(&plan, &args.item)?;
    let told = forecast::forecast(&plan, item, args.since.as_deref())?;
    if args.format == Format::Json {
        c.out.json(&told)?;
        return Ok(Outcome::Fine);
    }
    c.out.line(line(&plan, item, ""))?;
    let is = if let Done::Likely { day } = &told.done {
        format!("likely done {day}")
    } else {
        told.done.words()
    };
    c.out.line(Line::plain("    ").with(Style::BOLD, is))?;
    if !told.late_for.is_empty() {
        let whose = schedule::whose_days(&told.late_for);
        c.out
            .line(Line::plain("    ").with(Style::WRONG, format!("after it's due, for {whose}")))?;
    }
    let Some(before) = &told.before else {
        return Ok(Outcome::Fine);
    };
    let day = before.day.to_string();
    let point = if day == before.since {
        day
    } else {
        format!("{} ({day})", before.since)
    };
    let Some(was) = &before.done else {
        c.out.dim(format!("    it wasn't in the plan at {point}"))?;
        return Ok(Outcome::Fine);
    };
    let moved = match before.moved_hours.map(Effect::MovedHours) {
        Some(Effect::MovedHours(by)) if by.abs() < 0.005 => "  no change".to_owned(),
        Some(by) => format!("  now {}", forecast::effect_words(&plan, by)),
        None => String::new(),
    };
    c.out
        .line(Line::plain(format!("    at {point}: {}", was.words())).and(moved))?;
    let (moved, still): (Vec<&Cause>, Vec<&Cause>) = before.causes.iter().partition(|m| m.effect.is_some());
    if !moved.is_empty() {
        c.out.heading("What moved it", "")?;
    }
    let cap = args.cap.limit(LIST_SHOWN, args.format);
    let said = |m: &Cause| m.effect.map(|e| forecast::effect_words(&plan, e)).unwrap_or_default();
    let widest = moved.iter().take(cap).map(|m| text::width(&said(m))).max().unwrap_or(0);
    for cause in moved.iter().take(cap) {
        let effect = said(cause);
        let style = match cause.effect {
            Some(Effect::MovedHours(by)) if by < 0.0 => Style::DIM,
            Some(Effect::GainedDate) => Style::DIM,
            _ => Style::WARNING,
        };
        let indent = " ".repeat(4 + widest - text::width(&effect));
        let row = Line::plain(indent).with(style, effect);
        c.out.line(row.and(format!("  {}", cause.words())))?;
    }
    if moved.len() > cap {
        c.out
            .dim(format!("    and {} more: --all, or -n N", moved.len() - cap))?;
    }
    if !still.is_empty() {
        let count = text::count(still.len(), "other change");
        c.out.dim(format!(
            "    {count} to what it needs moved nothing; --format json has them"
        ))?;
    }
    Ok(Outcome::Fine)
}

pub(super) fn standup(c: &mut Context, args: &StandupArgs) -> Result<Outcome> {
    let plan = c.valid_plan()?;
    // Yours, unless you ask for someone else's or the team's; the team's if it can't tell who you are.
    let (who, unknown) = match &args.who {
        Some(who) => (Some(ops::person(&plan, who)?), None),
        None if args.teams.everyone || args.teams.team.is_some() => (None, None),
        None => match plan.me() {
            Ok(me) => (Some(me), None),
            Err(why) => (None, Some(why)),
        },
    };
    let teams = shown_teams(&plan, &args.teams)?;
    let query = read_query(&plan, args.query.as_deref())?;
    let wanted = matching(&plan, &query, None, |i| {
        teams.as_ref().is_none_or(|v| plan.is_of(i, &v.teams))
    })?;
    let mut s = Standup::new(&plan, args.start.as_deref(), who.as_deref(), &|i| {
        wanted.contains(&i.row)
    });
    if let Some(teams) = teams {
        s = s.of(teams, &|i| wanted.contains(&i.row));
    }
    let cap = args.cap.limit(STANDUP_SHOWN, args.format);
    if args.format == Format::Json {
        s.cut_to(cap);
        c.out.json(&s.data())?;
        return Ok(Outcome::Fine);
    }
    let person = who.as_ref().and_then(|w| plan.people.as_ref()?.get(w));
    let has_teams = plan.teams.as_ref().is_some_and(|t| !t.is_empty());
    let whose = match (person, &s.teams) {
        (Some(p), _) => p.label(),
        (None, Some(of)) => of.view.names().join(" and "),
        (None, None) if has_teams => "everyone".to_owned(),
        (None, None) => "the team".to_owned(),
    };
    let whose = format!("Standup for {whose}");
    c.out
        .line(Line::styled(Style::BOLD, whose).and(format!(", since {}", s.since_words())))?;
    if let Some(of) = &s.teams {
        say_chosen(c, &of.view)?;
    }
    if let Some(why) = unknown {
        c.out.dim(format!(
            "{}'s, because {why}. --for HANDLE gives one person's.",
            if has_teams { "Everyone" } else { "The team" }
        ))?;
    }
    let more = |c: &mut Context, all: usize, cap: usize| -> Result<()> {
        if all > cap {
            c.out.dim(format!(
                "    and {} more: {NAME} standup --all, -n N for more, or narrow it with --where",
                all - cap
            ))?;
        }
        Ok(())
    };
    c.out.heading("Changed", "")?;
    match &s.changed {
        Err(why) => c.out.dim(format!("    {why}"))?,
        Ok(report) if report.changes.is_empty() && report.other.is_empty() => c.out.dim("    nothing")?,
        Ok(report) => {
            for change in report.changes.iter().take(cap) {
                let by = text::join(change.credits.iter().map(|h| format!("@{h}")), " ");
                let by = if by.is_empty() {
                    Line::default()
                } else {
                    Line::plain("  ").with(Style::PERSON, by)
                };
                c.out.line(
                    Line::plain(format!(
                        "    {:<12} {}  {}",
                        change.change.words(),
                        change.id,
                        change.title
                    ))
                    .join(by),
                )?;
            }
            more(c, report.changes.len(), cap)?;
            if !report.other.is_empty() {
                c.out
                    .dim(format!("    and {}", text::count(report.other.len(), "other commit")))?;
            }
        }
    }
    let progress = |item: &Item| {
        let stale = if s.stale.contains(&item.id) {
            Line::plain("  ").with(Style::WRONG, "stale")
        } else {
            Line::default()
        };
        match s.branches.get(&item.id) {
            Some(on) if item.status == Status::Todo => stale.and("  ").join(started_on(on)),
            Some(on) => stale.and("  ").with(Style::DIM, format!("on {}", on.join(", "))),
            None => stale,
        }
    };
    let merged = |branch: &str| Line::plain("  ").with(Style::WARNING, format!("{branch} merged"));
    let plain = |items: &[&Item]| items.iter().map(|i| line(&plan, i, "    ")).collect::<Vec<_>>();
    let blocked: Vec<&Item> = s.blocked.iter().map(|(i, _)| *i).collect();
    let mut sections = vec![(
        "In progress",
        s.in_progress
            .iter()
            // One that only a branch has started is ready by the plan here, which isn't to be said of it.
            .map(|i| {
                let skip: &[Badge] = if i.status == Status::Todo { &[Badge::State] } else { &[] };
                line_without(&plan, i, "    ", skip).join(progress(i))
            })
            .collect::<Vec<_>>(),
    )];
    if !s.merged.is_empty() {
        sections.push((
            "Merged, not done?",
            s.merged
                .iter()
                .map(|(i, b)| line(&plan, i, "    ").join(merged(b)))
                .collect(),
        ));
    }
    sections.push(("Blocked", plain(&blocked))); // the line itself says on what
    sections.push((
        "Decisions owed",
        s.decisions
            .iter()
            .map(|(i, n)| {
                let free = plan.answering(i).is_none() && plan.doing(i).is_empty();
                let free = if free { Line::dim("  no owner") } else { Line::default() };
                line(&plan, i, "    ").join(free).join(holds_up(*n))
            })
            .collect(),
    ));
    if let Some(of) = &s.teams {
        let age = |days: Option<i64>| match days.and_then(|d| usize::try_from(d).ok()) {
            None => "new".to_owned(),
            Some(0) => "since today".to_owned(),
            Some(days) => format!("for {}", text::count(days, "day")),
        };
        let row = |u: &Untaken<'_>| {
            line(&plan, u.item, "    ")
                .and("  ")
                .with(Style::DIM, age(u.days(&plan)))
        };
        sections.push(("Untaken", of.untaken.iter().map(row).collect()));
    }
    // A large team has many that nobody has: those that hold up most, unless more are asked for.
    let decisions_cap = if who.is_some() && args.cap.count.is_none() && !args.cap.all {
        cap.min(s.decisions.len() - s.nobodys + UNOWNED_SHOWN)
    } else {
        cap
    };
    let met = |p: &Promise<'_>| match p.done_by {
        // The line itself says so.
        Some(day) if plan.is_overdue(p.item) => Line::plain("  ").with(Style::DIM, format!("likely done {day}")),
        Some(day) if p.at_risk => Line::plain("  ").with(Style::WRONG, {
            let why = if p.late_for.is_empty() {
                String::new()
            } else {
                format!(", for {}", schedule::whose_days(&p.late_for))
            };
            format!("at risk: likely done {day}{why}")
        }),
        Some(day) => Line::plain("  ").with(Style::DIM, format!("on track: likely done {day}")),
        None => {
            let style = if p.at_risk { Style::WRONG } else { Style::DIM };
            let why = p.held_by.map(|on| format!(": {}", plan.with_no_day(on)));
            Line::plain("  ").with(style, format!("no likely date{}", why.unwrap_or_default()))
        }
    };
    if !s.due.is_empty() {
        sections.push((
            "Due",
            s.due
                .iter()
                .map(|p| line_without(&plan, p.item, "    ", &[Badge::State]).join(met(p)))
                .collect(),
        ));
    }
    if !s.look_again.is_empty() {
        sections.push(("To look at again", plain(&s.look_again)));
    }
    let up_next = s
        .up_next
        .iter()
        .map(|r| line(&plan, r.item, "    ").join(after(turn(r))));
    sections.push(("Up next", up_next.collect()));
    for (heading, rows) in sections {
        let rest = if heading == "Due" {
            format!(" (likely dates are for {})", schedule::workers(&plan))
        } else {
            String::new()
        };
        c.out.heading(heading, rest)?;
        if rows.is_empty() {
            c.out.dim("    nothing")?;
        }
        let all = rows.len();
        let cap = if heading == "Decisions owed" {
            decisions_cap
        } else {
            cap
        };
        rows.into_iter().take(cap).try_for_each(|r| c.out.line(r))?;
        more(c, all, cap)?;
    }
    if let Some(of) = &s.teams {
        say_around(c, &of.around)?;
    }
    Ok(Outcome::Fine)
}

pub(super) fn review(c: &mut Context, args: &ReviewArgs) -> Result<Outcome> {
    let plan = c.plan()?;
    let branch = args.branch.as_deref().unwrap_or("HEAD");
    let review = review::review(&plan, branch, args.against.as_deref())?;
    if args.format == Format::Json {
        c.out.json(&review)?;
        return Ok(Outcome::Fine);
    }
    let report = &review.changes;
    let short = |sha: &str| text::slice_to(sha, 7).to_owned();
    c.out.line(
        Line::styled(Style::BOLD, format!("{} ({})", review.branch, short(&review.commit))).and(format!(
            ", since it left {} at {}: {}, {}",
            review.against,
            short(&review.left_at),
            text::count(report.commits.len(), "commit"),
            text::count(report.changes.len(), "item")
        )),
    )?;
    let cap = args.cap.limit(LIST_SHOWN, args.format);
    for change in report.changes.iter().take(cap) {
        c.out.line(Line::plain(format!(
            "  {:<12} {}  {}",
            change.change.words(),
            change.id,
            change.title
        )))?;
        let mut said: Vec<String> = change.fields.iter().map(since::FieldChange::words).collect();
        let sections: Vec<String> = if change.change == since::Happened::Added {
            Vec::new()
        } else {
            change.sections.clone()
        };
        let sections: Vec<String> = sections
            .iter()
            .map(|s| {
                if s.is_empty() {
                    "the opening".to_owned()
                } else {
                    format!("## {s}")
                }
            })
            .collect();
        if !sections.is_empty() {
            said.push(format!("text in {}", sections.join(", ")));
        }
        if !said.is_empty() {
            c.out.dim(format!("               {}", said.join("; ")))?;
        }
    }
    if report.changes.len() > cap {
        c.out.dim(format!(
            "  and {} more: {NAME} review --all, or -n N",
            report.changes.len() - cap
        ))?;
    }
    let added = &review.problems;
    if added.errors.is_empty() && added.warnings.is_empty() {
        c.out.blank()?;
        c.out.dim("It adds no problems.")?;
    } else {
        c.out.heading("Problems it adds", "")?;
        for problem in &added.errors {
            c.out.text(format!("  error: {problem}"))?;
        }
        for problem in &added.warnings {
            c.out.text(format!("  warning: {problem}"))?;
        }
    }
    Ok(Outcome::Fine)
}

fn repository(c: &Context) -> std::path::PathBuf {
    let around = |plan: &std::path::PathBuf| plan.canonicalize().ok()?.parent().map(std::path::Path::to_owned);
    c.dir
        .as_ref()
        .map_or_else(|| ".".into(), |plan| around(plan).unwrap_or_else(|| plan.clone()))
}

/// Installing is in the repository of the plan that `--dir` names, or else the one this is run in, plan or
/// not. What a hook runs works on the repository git runs it in.
pub(super) fn hooks(c: &mut Context, action: HookAction) -> Result<Outcome> {
    let mut pairs = String::new();
    let event = match &action {
        HookAction::Install => {
            let installed = hooks::install(&repository(c))?;
            installed.iter().try_for_each(|i| c.out.text(i.to_string()))?;
            return Ok(if installed.iter().any(hooks::Installed::is_left_out) {
                Outcome::Wrong
            } else {
                Outcome::Fine
            });
        }
        HookAction::Uninstall => {
            let report = hooks::uninstall(&repository(c))?;
            if report.is_empty() {
                c.out.text(format!("{NAME} isn't in this repository's hooks"))?;
            }
            report.iter().try_for_each(|l| c.out.text(l))?;
            return Ok(Outcome::Fine);
        }
        HookAction::MergeItem {
            base,
            ours,
            theirs,
            size,
            our_name,
            their_name,
        } => {
            // A git that's too old to fill these in leaves them as they were.
            let (ours_is, theirs_is) = if our_name == "%X" {
                ("ours", "theirs")
            } else {
                (our_name.as_str(), their_name.as_str())
            };
            let marks = Marks {
                size: (*size).clamp(1, 1000),
                ours: ours_is,
                theirs: theirs_is,
            };
            return Ok(Outcome::Code(hooks::merge_item([base, ours, theirs], &marks)));
        }
        HookAction::CommitMsg { file } => Event::CommitMsg { message: file },
        HookAction::PostCommit => Event::PostCommit,
        HookAction::PostMerge { squash } => Event::PostMerge { squash: squash == "1" },
        HookAction::PostRewrite { kind } => {
            io::stdin().read_to_string(&mut pairs)?;
            Event::PostRewrite {
                by: kind,
                pairs: &pairs,
            }
        }
        HookAction::PrePush => {
            io::stdin().read_to_string(&mut pairs)?;
            Event::PrePush { pushing: &pairs }
        }
        HookAction::PrepareCommitMsg { file, source, .. } => Event::PrepareCommitMsg { message: file, source },
    };
    let err = &mut c.err;
    let verdict = hooks::run(&event, &c.env, &mut |tone, message| {
        let (style, whole) = match tone {
            Tone::Done => (Style::GOOD, false),
            Tone::Fixed | Tone::Warn => (Style::WARNING, true),
            Tone::Refused => (Style::STOPPED, true),
            Tone::Note => (Style::PLAIN, false),
            Tone::Hint => (Style::DIM, true),
        };
        let said = if whole { style } else { Style::PLAIN };
        for (n, text) in message.split('\n').enumerate() {
            let start = if n == 0 {
                Line::styled(style.strong(), format!("{NAME}:")).and(" ")
            } else {
                Line::default()
            };
            let _ = err.line(start.with(said, text)); // if no one can be told, the commit matters more
        }
    })?;
    Ok(if verdict == Verdict::Stop {
        Outcome::Wrong
    } else {
        Outcome::Fine
    })
}

/// What an output file's ending says to draw.
const ENDINGS: [(&str, GraphFormat); 7] = [
    ("mmd", GraphFormat::Mermaid),
    ("md", GraphFormat::Mermaid),
    ("dot", GraphFormat::Dot),
    ("gv", GraphFormat::Dot),
    ("svg", GraphFormat::Svg),
    ("png", GraphFormat::Png),
    ("pdf", GraphFormat::Pdf),
];

pub(super) fn graph(c: &mut Context, args: &GraphArgs) -> Result<Outcome> {
    let plan = c.valid_plan()?;
    let ending = |path: &Path| path.extension().map(|e| e.to_string_lossy().to_lowercase());
    let from_ending = args.output.as_deref().map(|p| {
        ENDINGS
            .iter()
            .find(|(e, _)| ending(p).as_deref() == Some(*e))
            .map(|(_, f)| *f)
    });
    let format = match (args.format, from_ending) {
        (Some(format), _) | (None, Some(Some(format))) => format,
        (None, None) => GraphFormat::Mermaid,
        (None, Some(None)) => {
            let name = args
                .output
                .as_deref()
                .and_then(Path::file_name)
                .unwrap_or_default()
                .to_string_lossy();
            let endings = text::join(ENDINGS.iter().map(|(e, _)| format!(".{e}")), ", ");
            return Err(CliError::Said(format!(
                "can't tell what to draw from {name}: end it in {endings}, or say which with --format"
            )));
        }
    };
    let word = format.word();
    if format.image().is_some() && args.output.is_none() && io::stdout().is_terminal() {
        return Err(CliError::Said(format!(
            "{word} is binary; write it to a file with -o graph.{word}"
        )));
    }
    let query = read_query(&plan, args.query.as_deref())?;
    let matcher = query.matcher(&plan);
    let root = args.root.as_deref().map(|r| item_named(&plan, r)).transpose()?;
    let configured = match plan.config.text(Setting::GraphDirection) {
        Some("LR") => Direction::Right,
        _ => Direction::Down,
    };
    let shade = match (args.theme, plan.config.text(Setting::GraphTheme)) {
        (Some(theme), _) => theme,
        (None, Some("dark")) => Shade::Dark,
        _ => Shade::Light,
    };
    let options = Options {
        root,
        finished: args.all,
        detail: args.detail || plan.config.flag(Setting::GraphDetail),
        direction: args.direction.unwrap_or(configured),
    };
    let graph = Graph::new(&plan, options, Theme::configured(shade, &plan.config), |i| {
        matcher.matches(i)
    });
    let size = text::count(graph.size(), "item");
    if graph.size() == 0 {
        let more = if args.all { "" } else { "; --all includes finished work" };
        return Err(CliError::Said(format!("nothing to draw: no open work there{more}")));
    }
    if graph.size() > CROWDED {
        c.err.warning(format!(
            "that's {size}, too many to read in one picture, and slow to draw; give an item, like {NAME} graph {}, or narrow it \
             with --where",
            plan.ids.format(1),
        ))?;
    }
    let mut how = String::new();
    let data = match (format.image(), format) {
        (Some(image), _) => {
            let choice = args.renderer.unwrap_or_else(|| Choice::configured(&plan.config));
            let (data, renderer) = graph.image(image, choice)?;
            how = format!(", drawn by {}", renderer.word());
            data
        }
        (None, GraphFormat::Dot) => graph.dot().into_bytes(),
        (None, _) if args.output.as_deref().and_then(ending).as_deref() == Some("md") => {
            format!("```mermaid\n{}```\n", graph.mermaid()).into_bytes()
        }
        (None, _) => graph.mermaid().into_bytes(),
    };
    let Some(output) = &args.output else {
        match String::from_utf8(data) {
            Ok(text) if format.image().is_none() => c.out.raw(text.trim_end_matches('\n'))?,
            Ok(text) => c.out.bytes(text.as_bytes())?,
            Err(image) => c.out.bytes(image.as_bytes())?,
        }
        return Ok(Outcome::Fine);
    };
    // The way there starts here, so it's this repository's symlinks that could lead it astray, wherever the plan
    // is. Outside any, as in an archive someone unpacked, it's those from here down.
    let here = std::env::current_dir().map_err(|e| CliError::Said(format!("can't tell where this is: {e}")))?;
    let around = git::toplevel(&here).unwrap_or(here);
    files::check_no_symlink(&around, output).map_err(|e| CliError::Said(e.to_string()))?;
    let top = git::toplevel(&plan.root).unwrap_or_else(|_| plan.root.clone());
    files::write_output(&top, output, &data).map_err(|e| {
        CliError::Said(match e {
            files::FileError::Io { .. } => format!("can't write {e}"),
            refused => refused.to_string(), // which says what it is, and why
        })
    })?;
    c.out.text(format!("wrote {}: {size}, {word}{how}", output.display()))?;
    Ok(Outcome::Fine)
}
