//! The commands that show the plan: check, list, next, show and mine.

use std::collections::{BTreeSet, HashSet};

use serde::Serialize;

use super::{
    CliError, Context, Outcome, Result,
    args::{
        CheckArgs, FOUND_SHOWN, Format, LIST_SHOWN, ListArgs, MineArgs, NEXT_SHOWN, NextArgs, SearchArgs, ShownTeams,
        WaitingArgs, WorkloadArgs,
    },
    item_named,
};
use crate::branch::say_unread;
use hark_core::{
    NAME,
    change::archive,
    change::ops,
    format::characters::folded,
    format::item::{Handle, ItemId, Kind, Role, Status},
    format::parse,
    git,
    history::Mention,
    history::handoffs::{self, Handed},
    history::questions,
    history::review,
    history::waits::{self, Waited},
    plan::between::{self, Owed},
    plan::query::{Query, QueryError, check_label},
    plan::report::{Part, Report},
    plan::search::{In, Words},
    plan::shown::{Chosen, SETTING, View, chosen_in},
    plan::teamwork::Around,
    plan::workload,
    plan::{Item, Plan, Row},
    show,
    show::export,
    show::render::{
        self, Badge, dates, id_ranges, line, line_without, mention_line, named, people_line, started_on, teams_line,
        turn,
    },
    show::style::{Line, Style},
    text,
};

/// Commits shown for an item, or for a person.
const COMMITS: usize = 20;
/// Lists stand in no further than this many levels down.
const DEEPEST_INDENT: usize = 20;

pub(super) fn read_query(plan: &Plan, query: Option<&str>) -> Result<Query> {
    let text = query.unwrap_or_default();
    let failed = |source: QueryError| CliError::Query {
        query: text.to_owned(),
        source,
    };
    let query: Query = text.parse().map_err(failed)?;
    query.check(plan).map_err(failed)?;
    if query.asks_whats_ready() {
        plan.begun_on_branches();
    }
    Ok(query)
}

/// The items that match a query and have a label, where asked for.
pub(super) fn matching(
    plan: &Plan,
    query: &Query,
    label: Option<&str>,
    wanted: impl Fn(&Item) -> bool,
) -> Result<HashSet<Row>> {
    if let Some(label) = label {
        check_label(plan, label, None).map_err(|source| CliError::Query {
            query: String::new(),
            source,
        })?;
    }
    let label = label.map(folded);
    let labelled = |i: &Item| label.as_ref().is_none_or(|l| i.labels.iter().any(|x| folded(x) == *l));
    let matcher = query.matcher(plan);
    Ok(plan
        .items()
        .filter(|i| wanted(i) && labelled(i) && matcher.matches(i))
        .map(|i| i.row)
        .collect())
}

pub(super) fn check(c: &mut Context, args: &CheckArgs) -> Result<Outcome> {
    let plan = c.plan()?;
    let mut report = review::problems(&plan);
    let mut new = if args.new || args.against.is_some() {
        let left = review::left(&plan, "HEAD", args.against.as_deref())?;
        let before = review::plan_at(&plan, &left.at)?;
        let mut added = review::added(&review::problems(&before), &report);
        let mut idle = Report::default();
        review::idle_trailers(&plan, &left.at, &mut idle)?;
        added.errors.extend(idle.errors());
        added.warnings.extend(idle.warnings());
        Some((left, added))
    } else {
        None
    };
    if let Some(from) = &args.commits {
        // What GitHub gives for a branch's first push. There's nothing before it to go by.
        if from.bytes().all(|b| b == b'0') {
            c.err
                .warning("there's no commit to read from, so no trailers were checked")?;
        } else {
            review::idle_trailers(&plan, &review::point(&plan, from)?, &mut report)?;
        }
    }
    // Some of what it looks for wasn't looked for, so it can't say that all is well.
    if let Some(why) = git::found_too_old() {
        report.error(Part::Extra, "git", why);
        if let Some((_, added)) = &mut new {
            added
                .errors
                .extend(report.errors().into_iter().filter(|p| p.message == why));
        }
    }
    let errors = new
        .as_ref()
        .map_or_else(|| report.errors().len(), |(_, added)| added.errors.len());
    let outcome = if errors > 0 { Outcome::Wrong } else { Outcome::Fine };
    if args.format == Format::Json {
        let against = new.as_ref().map(|(left, _)| Against {
            name: &left.name,
            commit: &left.at,
        });
        let (errors, warnings) = match &new {
            Some((_, added)) => (added.errors.clone(), added.warnings.clone()),
            None => (report.errors(), report.warnings()),
        };
        c.out.json(&Checked {
            ok: errors.is_empty(),
            against,
            errors,
            warnings,
        })?;
        return Ok(outcome);
    }
    if let Some((left, added)) = new {
        let all = report.errors().len();
        report = Report::default();
        for problem in added.errors.iter().chain(&added.warnings) {
            report.add(Part::Extra, problem.severity, &problem.place, problem.message.clone());
        }
        c.out.report(&report)?;
        if errors == 0 {
            let before = if all > 0 {
                format!("; {} it had already", text::count(all, "error"))
            } else {
                String::new()
            };
            c.out.marked(
                "ok",
                Style::GOOD,
                format!("nothing new since it left {} ({}){before}", left.name, left.short()),
            )?;
        }
        return Ok(outcome);
    }
    c.out.report(&report)?;
    if errors > 0 {
        return Ok(outcome);
    }
    let by_kind = plan.kind_counts();
    let mut counts: Vec<String> = Kind::ALL
        .iter()
        .map(|k| text::count(by_kind.get(k).copied().unwrap_or(0), k.word()))
        .collect();
    if !plan.archived().is_empty() {
        counts.push(format!("{} archived", plan.archived().len()));
    }
    let warnings = report.warnings().len();
    if warnings > 0 {
        counts.push(text::count(warnings, "warning"));
    }
    c.out.marked("ok", Style::GOOD, counts.join(", "))?;
    let ready = archive::archivable_items(&plan).len();
    if ready > 0 {
        c.out.dim(format!(
            "{} could be archived, if the plan feels slow: {NAME} archive",
            text::count(ready, "finished item")
        ))?;
    }
    Ok(outcome)
}

#[derive(Serialize)]
struct Listed<'p> {
    #[serde(flatten)]
    item: export::ItemData<'p>,
    depth: usize,
    matches: bool,
}

#[derive(Serialize)]
struct Page<'p> {
    items: Vec<Listed<'p>>,
    more: usize,
    /// How many match below the levels that `--depth` shows.
    deeper: usize,
    archived: Vec<Archived<'p>>,
}

/// An item in the archive, where it's found.
#[derive(Serialize)]
struct Archived<'p> {
    id: &'p ItemId,
    path: Option<String>,
}

/// What `check` found, and against what, if only what's new is told.
#[derive(Serialize)]
struct Checked<'r> {
    ok: bool,
    against: Option<Against<'r>>,
    errors: Vec<hark_core::plan::report::Problem>,
    warnings: Vec<hark_core::plan::report::Problem>,
}

#[derive(Serialize)]
struct Against<'r> {
    name: &'r str,
    commit: &'r str,
}

/// An item a search found, and the line it was found in.
#[derive(Serialize)]
struct Found<'p> {
    #[serde(flatten)]
    item: export::ItemData<'p>,
    near: bool,
    excerpt: Option<String>,
}

#[derive(Serialize)]
struct Hits<'p> {
    items: Vec<Found<'p>>,
    more: usize,
}

/// An item and all that's known of it: what `show` says.
#[derive(Serialize)]
struct Shown<'p> {
    #[serde(flatten)]
    item: export::ItemData<'p>,
    archived: bool,
    blocks: Vec<&'p ItemId>,
    ancestors: Vec<&'p ItemId>,
    branches: Vec<BranchOf>,
    commits: Vec<Mention>,
    body: String,
}

#[derive(Serialize)]
struct BranchOf {
    name: String,
    merged: bool,
}

/// An archived item, as `show` says it.
#[derive(Serialize)]
struct ShownArchived {
    id: ItemId,
    title: String,
    kind: Option<String>,
    status: Option<String>,
    archived: bool,
    path: String,
}

/// One item that `show` was asked for, wherever it is.
#[derive(Serialize)]
#[serde(untagged)]
enum ShownAny<'p> {
    Here(Box<Shown<'p>>),
    Archived(ShownArchived),
}

pub(super) fn list(c: &mut Context, args: &ListArgs) -> Result<Outcome> {
    let plan = c.valid_plan()?;
    let format = json_if_fields(args.format, &args.fields);
    let query = read_query(&plan, args.query.as_deref())?;
    // A parent stays visible while anything under it matches, so a match keeps its context.
    let matched = matching(&plan, &query, args.label.as_deref(), |i| !args.open || i.is_open())?;
    let shown = plan.with_ancestors(matched.iter().copied(), |_| true);
    let start = match &args.root {
        Some(root) => vec![item_named(&plan, root)?],
        None => plan.roots_in_order().collect(),
    };
    let matches = |walked: &[(&Item, usize)]| walked.iter().filter(|(i, _)| matched.contains(&i.row)).count();
    let all = args
        .depth
        .map(|_| matches(&plan.walk(start.clone(), None, |i| shown.contains(&i.row))));
    let mut walked = plan.walk(start, args.depth, |i| shown.contains(&i.row));
    let deeper = all.map_or(0, |all| all.saturating_sub(matches(&walked)));
    if format == Format::Json && !args.parents {
        // A script that takes every id it's given should have asked for each.
        walked.retain(|(i, _)| matched.contains(&i.row));
    }
    let archived = if args.query.is_some() && args.root.is_none() {
        query.in_archive(&plan)
    } else {
        Vec::new()
    };
    read_begun(&plan, walked.iter().map(|(i, _)| *i));
    // So many matches are shown, with whatever is above them; what's left is how many matches are.
    let cap = args.cap.limit(LIST_SHOWN, format);
    // Right after the last match shown, so that nothing above a match that isn't shown is.
    let at: Vec<usize> = (0..walked.len())
        .filter(|n| walked.get(*n).is_some_and(|(i, _)| matched.contains(&i.row)))
        .collect();
    let cut = match cap.checked_sub(1) {
        _ if at.len() <= cap => walked.len(),
        Some(last) => at.get(last).map_or(walked.len(), |at| at + 1),
        None => 0,
    };
    let hidden = walked
        .get(cut..)
        .unwrap_or_default()
        .iter()
        .filter(|(i, _)| matched.contains(&i.row))
        .count();
    if format == Format::Json {
        let shown = walked.iter().take(cut);
        let items = shown.map(|(i, depth)| Listed {
            item: export::item(&plan, i),
            depth: *depth,
            matches: matched.contains(&i.row),
        });
        let items: Vec<Listed<'_>> = items.collect();
        let place = |id: &ItemId| {
            plan.archived()
                .get(id)
                .map(|p| export::path_in_repository(&plan, &format!("{}/{p}", hark_core::format::place::ARCHIVE)))
        };
        let archived: Vec<_> = archived.iter().map(|id| Archived { id, path: place(id) }).collect();
        json_out(
            c,
            &args.fields,
            &Page {
                items,
                more: hidden,
                deeper,
                archived,
            },
        )?;
        return Ok(Outcome::Fine);
    }
    let mut rows = Vec::new();
    let mut gap = false; // a blank line after each top-level item that has children
    for (item, depth) in walked.iter().take(cut) {
        if *depth == 0 {
            if gap {
                rows.push(Line::default());
            }
            gap = item.has_children() && args.depth != Some(1);
        }
        let mut row = line(&plan, item, &"    ".repeat((*depth).min(DEEPEST_INDENT)));
        let progress = plan.progress(item);
        if !progress.is_empty() {
            row = row.and("  ").with(Style::DIM, progress.to_string());
        }
        if let Some(elsewhere) = plan.elsewhere(item) {
            row = row.and("  ").with(Style::DIM, elsewhere.briefly(&plan));
        }
        rows.push(row);
    }
    c.out.lines(rows)?;
    if hidden > 0 {
        c.out.blank()?;
        c.out.dim(format!(
            "and {hidden} more: {NAME} list --all, -n N for more, or narrow it with --where or an item"
        ))?;
    }
    if let Some(depth) = args
        .depth
        .filter(|_| deeper > 0 && (args.query.is_some() || args.label.is_some()))
    {
        c.out.blank()?;
        let (matches, are) = if deeper == 1 {
            ("match", "is")
        } else {
            ("matches", "are")
        };
        c.out
            .dim(format!("{deeper} {matches} {are} deeper than --depth {depth}"))?;
    }
    if let Some(first) = archived.first() {
        if gap && hidden == 0 {
            c.out.blank()?;
        }
        let nothing = if shown.is_empty() { "nothing in the plan; " } else { "" };
        let count = text::count(archived.len(), "archived item");
        let ranges = id_ranges(&plan.ids, archived.iter().copied());
        c.out.dim(format!(
            "{nothing}{count} with a title like that: {ranges}; {NAME} show {first}"
        ))?;
    } else if shown.is_empty() && !plan.is_empty() {
        c.out.dim("nothing matches")?;
    }
    Ok(Outcome::Fine)
}

/// Read what branches have begun, which is said of an item in place of "ready", if any of these is to do.
fn read_begun<'p>(plan: &Plan, mut items: impl Iterator<Item = &'p Item>) {
    if items.any(|i| i.is_open()) {
        plan.begun_on_branches();
    }
}

fn json_if_fields(format: Format, fields: &[String]) -> Format {
    if fields.is_empty() { format } else { Format::Json }
}

/// JSON with only these fields of each item in it, or every field if none are named. An item is whatever has
/// an id and a title.
pub(super) fn json_out(c: &mut Context, fields: &[String], data: &impl Serialize) -> Result<()> {
    let mut value = serde_json::to_value(data).map_err(|e| CliError::Said(e.to_string()))?;
    if !fields.is_empty() {
        let mut known = std::collections::BTreeSet::new();
        keep(&mut value, fields, &mut known);
        if let Some(wrong) = fields.iter().find(|f| !known.is_empty() && !known.contains(f.as_str())) {
            let all = text::join(known.iter(), ", ");
            return Err(CliError::Said(format!("no field {wrong}; an item has {all}")));
        }
    }
    Ok(c.out.json(&value)?)
}

fn keep(value: &mut serde_json::Value, fields: &[String], known: &mut std::collections::BTreeSet<String>) {
    match value {
        serde_json::Value::Array(all) => all.iter_mut().for_each(|v| keep(v, fields, known)),
        serde_json::Value::Object(map) if map.contains_key("id") && map.contains_key("title") => {
            known.extend(map.keys().cloned());
            map.retain(|key, _| fields.contains(key));
        }
        serde_json::Value::Object(map) => map.values_mut().for_each(|v| keep(v, fields, known)),
        _ => {}
    }
}

/// Columns of the line that a word was found in.
const EXCERPT: usize = 100;

pub(super) fn search(c: &mut Context, args: &SearchArgs) -> Result<Outcome> {
    let plan = c.valid_plan()?;
    let format = json_if_fields(args.format, &args.fields);
    let query = read_query(&plan, args.query.as_deref())?;
    let wanted = matching(&plan, &query, None, |i| !args.open || i.is_open())?;
    let typed = args.words.join(" ");
    let words = Words::new(&typed);
    if words.is_empty() {
        return Err(CliError::Said(format!("there's no word in '{typed}'")));
    }
    let hits = words.search(&plan, In::Everything, |i| wanted.contains(&i.row));
    read_begun(&plan, hits.iter().filter_map(|h| plan.at(h.row)));
    let cap = args.cap.limit(FOUND_SHOWN, format);
    let more = hits.len().saturating_sub(cap);
    let shown = hits.iter().take(cap).filter_map(|h| Some((plan.at(h.row)?, h.near)));
    let found: Vec<(&Item, bool, Option<String>)> = shown
        .map(|(i, near)| (i, near, words.excerpt(&plan, i, EXCERPT)))
        .collect();
    if format == Format::Json {
        let items: Vec<Found<'_>> = found
            .into_iter()
            .map(|(i, near, excerpt)| Found {
                item: export::item(&plan, i),
                near,
                excerpt,
            })
            .collect();
        json_out(c, &args.fields, &Hits { items, more })?;
        return Ok(Outcome::Fine);
    }
    let mut rows = Vec::new();
    let mut nearly = false;
    for (item, near, excerpt) in &found {
        if *near && !nearly {
            let gap = (!rows.is_empty()).then(Line::default);
            rows.extend(gap);
            rows.push(Line::dim("Nearly that:"));
            nearly = true;
        }
        rows.push(line(&plan, item, "").join(inside(&plan, item)));
        rows.extend(excerpt.as_ref().map(|e| Line::plain("    ").with(Style::DIM, e)));
    }
    c.out.lines(rows)?;
    if found.is_empty() {
        c.out.dim("nothing like that")?;
    } else if more > 0 {
        c.out.blank()?;
        c.out.dim(format!(
            "and {more} more: another word finds it sooner; or --all, or -n N"
        ))?;
    }
    Ok(Outcome::Fine)
}

/// Each of these, to go after an item.
pub(super) fn after(marks: Vec<Line>) -> Line {
    marks
        .into_iter()
        .fold(Line::default(), |out, mark| out.and("  ").join(mark))
}

/// What an item is in, after it.
fn inside(plan: &Plan, item: &Item) -> Line {
    plan.parent(item)
        .map(|p| Line::plain("  ").with(Style::DIM, format!("in {} {}", p.id, p.shown())))
        .unwrap_or_default()
}

/// What `take` ends with where there's nothing to take, so that a script can tell that from a mistake.
const NOTHING_TO_TAKE: u8 = 3;

/// Start the first item that's ready, and show it.
fn take(c: &mut Context, args: &NextArgs) -> Result<Outcome> {
    let plan = c.valid_plan()?;
    say_unread(c, &plan)?;
    let mut failed = None;
    let taken = super::edit::open(c, false)?.take(|plan| {
        ready_for(plan, args).unwrap_or_else(|why| {
            failed = Some(why);
            Vec::new()
        })
    })?;
    if let Some(why) = failed {
        return Err(why);
    }
    let format = json_if_fields(args.format, &args.fields);
    let Some((id, done)) = taken else {
        if format == Format::Json {
            c.out.json(&[(); 0])?;
        }
        c.err.note("nothing is ready that nobody has")?;
        return Ok(Outcome::Code(NOTHING_TO_TAKE));
    };
    if format == Format::Text {
        super::edit::tell(c, &done.change, &done.warnings, false)?;
        c.out.blank()?;
    }
    show(c, &[id.to_string()], format, &args.fields)
}

/// What's ready of what was asked for, in the order to take it in.
fn ready_for(plan: &Plan, args: &NextArgs) -> Result<Vec<ItemId>> {
    let who = args.who.as_deref().map(|w| ops::person(plan, w)).transpose()?;
    let teams = shown_teams(plan, &args.teams)?;
    let me = plan.people.as_ref().and_then(|_| plan.me().ok());
    let query = read_query(plan, args.query.as_deref())?;
    let wanted = matching(plan, &query, args.label.as_deref(), |i| {
        who.as_ref().is_none_or(|w| plan.involves(i, w)) && teams.as_ref().is_none_or(|v| plan.is_of(i, &v.teams))
    })?;
    let first = who.as_ref().or(me.as_ref()).map(Handle::as_str);
    let ready = plan.work_lists(first, plan.begun_on_branches()).ready;
    let ready = ready.into_iter().filter(|r| wanted.contains(&r.item.row));
    Ok(ready.map(|r| r.item.id.clone()).collect())
}

pub(super) fn next(c: &mut Context, args: &NextArgs) -> Result<Outcome> {
    if args.take {
        return take(c, args);
    }
    let plan = c.valid_plan()?;
    let format = json_if_fields(args.format, &args.fields);
    let who = args.who.as_deref().map(|w| ops::person(&plan, w)).transpose()?;
    let teams = shown_teams(&plan, &args.teams)?;
    // Your work first, when hark knows who you are: what's assigned to you, then what you own.
    let me = plan.people.as_ref().and_then(|_| plan.me().ok());
    let begun = plan.begun_on_branches();
    say_unread(c, &plan)?;
    let mut lists = plan.work_lists(who.as_ref().or(me.as_ref()).map(Handle::as_str), begun);
    if who.is_some() || teams.is_some() || args.query.is_some() || args.label.is_some() {
        let query = read_query(&plan, args.query.as_deref())?;
        let wanted = matching(&plan, &query, args.label.as_deref(), |i| {
            who.as_ref().is_none_or(|w| plan.involves(i, w)) && teams.as_ref().is_none_or(|v| plan.is_of(i, &v.teams))
        })?;
        lists.handed.retain(|i| wanted.contains(&i.row));
        lists.started.retain(|i| wanted.contains(&i.row));
        lists.ready.retain(|r| wanted.contains(&r.item.row));
        lists.decisions.retain(|(i, _)| wanted.contains(&i.row));
    }
    let yours = |item: &Item| {
        let yours = me
            .as_ref()
            .is_some_and(|me| item.has_role(me, Role::Assignee) || item.has_role(me, Role::Owner));
        if yours {
            Line::plain("  ").with(Style::GOOD, "yours")
        } else {
            Line::default()
        }
    };
    let stale = if lists.started.is_empty() {
        BTreeSet::new()
    } else {
        questions::stale(&plan)
    };
    // A person can't take in thousands of lines, nor can an agent decide from them: the most urgent of
    // each, and how many more, unless --all.
    let cap = args.cap.limit(NEXT_SHOWN, format);
    let handed: Vec<&Item> = lists.handed.iter().take(cap).copied().collect();
    let handed = handoffs::handed(&plan, &handed);
    if format == Format::Json {
        #[derive(Serialize)]
        struct Owed<'p> {
            #[serde(flatten)]
            item: export::ItemData<'p>,
            holds_up: usize,
        }
        #[derive(Serialize)]
        struct Started<'p> {
            #[serde(flatten)]
            item: export::ItemData<'p>,
            /// The branches it was begun on, if it's still todo here.
            started_on: &'p [String],
            /// It's in progress, and nothing has touched it for a while.
            stale: bool,
        }
        #[derive(Serialize)]
        struct Startable<'p> {
            #[serde(flatten)]
            item: export::ItemData<'p>,
            unlocks: Option<&'p ItemId>,
            early_before: Option<&'p ItemId>,
        }
        #[derive(Serialize)]
        struct Given<'p> {
            #[serde(flatten)]
            item: export::ItemData<'p>,
            handed: Handed,
        }
        #[derive(Serialize)]
        struct Counts {
            handed_to_you: usize,
            in_progress: usize,
            ready: usize,
            decisions: usize,
        }
        #[derive(Serialize)]
        struct Next<'p> {
            #[serde(rename = "for")]
            who: Option<&'p Handle>,
            /// Null for everyone's.
            teams: Option<Vec<&'p str>>,
            /// Those that were asked for, with --deep.
            deep: Option<Vec<&'p str>>,
            /// What `hark teams show` has, if that's why it's those.
            teams_chosen: Option<String>,
            /// The levels below those teams, and above them.
            around: Option<Around>,
            handed_to_you: Vec<Given<'p>>,
            in_progress: Vec<Started<'p>>,
            ready: Vec<Startable<'p>>,
            decisions: Vec<Owed<'p>>,
            counts: Counts,
        }
        json_out(
            c,
            &args.fields,
            &Next {
                who: who.as_ref(),
                teams: teams.as_ref().map(View::names),
                deep: teams.as_ref().and_then(View::deep_names),
                teams_chosen: chosen_in(teams.as_ref()),
                around: teams.as_ref().map(|t| plan.around(t)),
                handed_to_you: lists
                    .handed
                    .iter()
                    .take(cap)
                    .zip(handed)
                    .map(|(i, handed)| Given {
                        item: export::item(&plan, i),
                        handed,
                    })
                    .collect(),
                in_progress: lists
                    .started
                    .iter()
                    .take(cap)
                    .map(|i| {
                        // Said for each here, even with none.
                        let mut item = export::item(&plan, i);
                        item.started_on = &[];
                        let started_on = begun.get(&i.id).map(Vec::as_slice).unwrap_or_default();
                        Started {
                            item,
                            started_on,
                            stale: stale.contains(&i.id),
                        }
                    })
                    .collect(),
                ready: lists
                    .ready
                    .iter()
                    .take(cap)
                    .map(|r| Startable {
                        item: export::item(&plan, r.item),
                        unlocks: r.unlocks.map(|i| &i.id),
                        early_before: r.before.map(|i| &i.id),
                    })
                    .collect(),
                decisions: lists
                    .decisions
                    .iter()
                    .take(cap)
                    .map(|(i, n)| Owed {
                        item: export::item(&plan, i),
                        holds_up: *n,
                    })
                    .collect(),
                counts: Counts {
                    handed_to_you: lists.handed.len(),
                    in_progress: lists.started.len(),
                    ready: lists.ready.len(),
                    decisions: lists.decisions.len(),
                },
            },
        )?;
        return Ok(Outcome::Fine);
    }
    if let Some(person) = who.as_ref().and_then(|w| plan.people.as_ref()?.get(w)) {
        c.out.dim(format!("What involves {}", person.label()))?;
        c.out.blank()?;
    }
    if let Some(teams) = &teams {
        c.out.dim(format!("What {} has", teams.said()))?;
        say_chosen(c, teams)?;
        c.out.blank()?;
    }
    let more = |c: &mut Context, all: usize| {
        if all > cap {
            let how = format!("{NAME} next --all, -n N for more, or narrow it with --where");
            c.out
                .line(Line::plain("    ").with(Style::DIM, format!("and {} more: {how}", all - cap)))?;
        }
        Ok::<(), CliError>(())
    };
    if !lists.handed.is_empty() {
        c.out
            .line(Line::styled(Style::BOLD, "Handed to you").and(format!(" ({})", lists.handed.len())))?;
        for (item, how) in lists.handed.iter().zip(&handed) {
            c.out
                .line(line(&plan, item, "    ").join(how.line()).join(inside(&plan, item)))?;
        }
        more(c, lists.handed.len())?;
        c.out.blank()?;
    }
    if !lists.started.is_empty() {
        c.out
            .line(Line::styled(Style::BOLD, "In progress").and(format!(" ({})", lists.started.len())))?;
        for item in lists.started.iter().take(cap) {
            let row = match begun.get(&item.id) {
                // The plan here has it as ready, which isn't to be said of it.
                Some(on) => line_without(&plan, item, "    ", &[Badge::State])
                    .and("  ")
                    .join(started_on(&plan, item, on)),
                None => line(&plan, item, "    "),
            };
            let row = if stale.contains(&item.id) {
                row.and("  ").with(Style::WRONG, "stale")
            } else {
                row
            };
            c.out.line(row.join(yours(item)).join(inside(&plan, item)))?;
        }
        more(c, lists.started.len())?;
        c.out.blank()?;
    }
    c.out
        .line(Line::styled(Style::BOLD, "Ready").and(format!(" ({})", lists.ready.len())))?;
    if lists.ready.is_empty() {
        c.out.line(Line::plain("    ").with(Style::DIM, "nothing"))?;
    }
    for ready in lists.ready.iter().take(cap) {
        let item = ready.item;
        c.out.line(
            line(&plan, item, "    ")
                .join(yours(item))
                .join(after(turn(ready)))
                .join(inside(&plan, item)),
        )?;
    }
    more(c, lists.ready.len())?;
    if !lists.decisions.is_empty() {
        c.out
            .heading("Waiting on a decision", format!(" ({})", lists.decisions.len()))?;
        for (item, holds) in lists.decisions.iter().take(cap) {
            c.out.line(
                line(&plan, item, "    ")
                    .join(holds_up(*holds))
                    .join(inside(&plan, item)),
            )?;
        }
        more(c, lists.decisions.len())?;
    }
    if let Some(teams) = &teams {
        say_around(c, &plan.around(teams))?;
    }
    Ok(Outcome::Fine)
}

/// The teams asked for; None for everyone.
pub(super) fn shown_teams<'p>(plan: &'p Plan, asked: &ShownTeams) -> Result<Option<View<'p>>> {
    match &asked.team {
        Some(typed) => {
            let view = ops::teams_shown(plan, typed)?;
            Ok(if asked.deep {
                view.map(|v| v.with_all_in(plan))
            } else {
                view
            })
        }
        None => Ok(None),
    }
}

/// That someone chose which teams are shown, and what of that can't be.
pub(super) fn say_chosen(c: &mut Context, view: &View<'_>) -> Result<()> {
    let chosen = &view.chosen;
    if !chosen.is_empty() {
        c.out.dim(format!("by `{NAME} teams show`: {chosen}"))?;
    }
    say_unknown(c, chosen)
}

pub(super) fn say_unknown(c: &mut Context, chosen: &Chosen) -> Result<()> {
    if !chosen.unknown.is_empty() {
        let gone = text::join(&chosen.unknown, ", ");
        c.err.warning(format!(
            "{SETTING} in git's config has what isn't a team here, passed over: {gone}"
        ))?;
    }
    Ok(())
}

/// How much there is at the levels that aren't shown, and how to see it.
pub(super) fn say_around(c: &mut Context, around: &Around) -> Result<()> {
    if !around.below.is_empty() {
        c.out.heading("Below", "")?;
        for level in &around.below {
            let untaken = match level.untaken {
                0 => Line::default(),
                n => Line::plain(", ").with(Style::WARNING, format!("{n} untaken")),
            };
            let row = Line::plain("    ").with(Style::BOLD, &level.team);
            c.out.line(row.and(format!("  {} open", level.open)).join(untaken))?;
        }
    }
    if !around.above.is_empty() {
        c.out.heading("Above", "")?;
        for level in &around.above {
            let row = Line::plain("    ").with(Style::BOLD, &level.team).and("  ");
            c.out
                .line(row.with(Style::WARNING, format!("{} untaken", level.untaken)))?;
        }
    }
    Ok(())
}

pub(super) fn waiting(c: &mut Context, args: &WaitingArgs) -> Result<Outcome> {
    let plan = c.valid_plan()?;
    let who = args.who.as_deref().map(|w| ops::person(&plan, w)).transpose()?;
    let query = read_query(&plan, args.query.as_deref())?;
    let wanted = matching(&plan, &query, None, |_| true)?;
    let mut all = waits::waited(&plan, &|i| wanted.contains(&i.row));
    all.retain(|w| who.as_ref().is_none_or(|who| waits::concerns(w, who)));
    let cap = args.cap.limit(NEXT_SHOWN, args.format);
    if let Some(view) = shown_teams(&plan, &args.teams)? {
        all.retain(|w| plan.is_of(w.on, &view.teams));
        let between = between::between(&plan, &view, &|i| wanted.contains(&i.row));
        if args.format == Format::Json {
            #[derive(Serialize)]
            struct Both<'p> {
                teams: Vec<&'p str>,
                deep: Option<Vec<&'p str>>,
                from_others: Vec<between::OwedData<'p>>,
                for_others: Vec<between::OwedData<'p>>,
                outside: Vec<waits::WaitedData<'p>>,
            }
            c.out.json(&Both {
                teams: view.names(),
                deep: view.deep_names(),
                from_others: between.from_others.iter().take(cap).map(Owed::data).collect(),
                for_others: between.for_others.iter().take(cap).map(Owed::data).collect(),
                outside: all.iter().take(cap).map(|w| w.data(&plan)).collect(),
            })?;
            return Ok(Outcome::Fine);
        }
        let names = view.said();
        say_chosen(c, &view)?;
        say_owed(
            c,
            &plan,
            &format!("{names} waits for"),
            "from",
            &between.from_others,
            cap,
        )?;
        c.out.blank()?;
        say_owed(c, &plan, &format!("Waits for {names}"), "for", &between.for_others, cap)?;
        if all.is_empty() {
            return Ok(Outcome::Fine);
        }
        c.out.heading("From outside the plan", "")?;
    }
    if args.format == Format::Json {
        let all: Vec<_> = all.iter().take(cap).map(|w| w.data(&plan)).collect();
        c.out.json(&all)?;
        return Ok(Outcome::Fine);
    }
    if all.is_empty() {
        c.out
            .dim("nothing waits for an event or a link, and nothing is on hold")?;
        return Ok(Outcome::Fine);
    }
    let age = |w: &Waited<'_>| match w.days(&plan) {
        None => "new".to_owned(),
        Some(0) => "today".to_owned(),
        Some(days) => text::count(usize::try_from(days).unwrap_or_default(), "day"),
    };
    let widest = all.iter().take(cap).map(|w| text::width(&age(w))).max().unwrap_or(0);
    for w in all.iter().take(cap) {
        let age = age(w);
        let indent = " ".repeat(widest - text::width(&age));
        let mut row = Line::plain(indent).with(Style::DIM, age).and("  ");
        row = row.join(render::waited(&plan, w.wait));
        row = row
            .join(holds_up(w.holds))
            .and(format!("  {} {}", w.on.id, w.on.shown()));
        let ask = text::join(w.ask.iter().map(|h| format!("@{h}")), " ");
        row = if ask.is_empty() {
            row.with(Style::DIM, "  nobody to ask")
        } else {
            row.and("  ask ").with(Style::PERSON, ask)
        };
        c.out.line(row)?;
    }
    if all.len() > cap {
        c.out.dim(format!(
            "and {} more: {NAME} waiting --all, -n N for more, or narrow it with --where",
            all.len() - cap
        ))?;
    }
    if plan.history.is_cut_short() {
        c.out
            .dim("this clone's history is cut short, so some may have waited for longer")?;
    }
    Ok(Outcome::Fine)
}

pub(super) fn workload(c: &mut Context, args: &WorkloadArgs) -> Result<Outcome> {
    let plan = c.valid_plan()?;
    let who = args.who.as_deref().map(|w| ops::person(&plan, w)).transpose()?;
    let teams = shown_teams(&plan, &args.teams)?;
    let query = read_query(&plan, args.query.as_deref())?;
    let wanted = matching(&plan, &query, None, |_| true)?;
    let all = workload::workload(&plan, teams.as_ref(), who.as_deref(), &|i| wanted.contains(&i.row));
    if args.format == Format::Json {
        c.out.json(&all)?;
        return Ok(Outcome::Fine);
    }
    if let Some(view) = &teams {
        say_chosen(c, view)?;
    }
    c.out.lines(show::workload::lines(&plan, &all))?;
    Ok(Outcome::Fine)
}

/// What's owed one way between teams. `way`: from or for the teams on the other side.
fn say_owed(c: &mut Context, plan: &Plan, title: &str, way: &str, all: &[Owed<'_>], cap: usize) -> Result<()> {
    c.out
        .line(Line::styled(Style::BOLD, title).and(format!(" ({})", all.len())))?;
    if all.is_empty() {
        c.out.dim("    nothing")?;
    }
    for owed in all.iter().take(cap) {
        let teams = if owed.teams.is_empty() {
            "no team".to_owned()
        } else {
            owed.teams.join(", ")
        };
        let needed = match owed.needed_by {
            Some(day) => format!("needed by {day}"),
            None => "needed by no date".to_owned(),
        };
        let likely = match (owed.likely, owed.days_late()) {
            (None, _) => ", no likely date".to_owned(),
            (Some(day), None) => format!(", likely done {day}"),
            (Some(day), Some(late)) => {
                let late = text::count(usize::try_from(late).unwrap_or_default(), "day");
                format!(", likely done {day}, {late} late")
            }
        };
        let style = if owed.is_late() { Style::WRONG } else { Style::DIM };
        let ids = id_ranges(
            &plan.ids,
            &owed.needed_for.iter().map(|i| i.id.clone()).collect::<Vec<_>>(),
        );
        c.out.line(
            line_without(
                plan,
                owed.item,
                "    ",
                &[Badge::State, Badge::Due, Badge::Labels, Badge::Estimate],
            )
            .and(format!("  {way} "))
            .with(Style::BOLD, teams)
            .and("  ")
            .with(style, format!("{needed}{likely}"))
            .with(Style::DIM, format!("  for {ids}")),
        )?;
    }
    if all.len() > cap {
        let how = format!("{NAME} waiting --all, -n N for more, or narrow it with --where");
        c.out.dim(format!("    and {} more: {how}", all.len() - cap))?;
    }
    Ok(())
}

pub(super) fn holds_up(n: usize) -> Line {
    if n == 0 {
        Line::default()
    } else {
        Line::plain("  ").with(Style::WARNING, format!("holds up {}", text::count(n, "item")))
    }
}

pub(super) fn show(c: &mut Context, ids: &[String], format: Format, fields: &[String]) -> Result<Outcome> {
    let format = if fields.is_empty() { format } else { Format::Json };
    let plan = c.valid_plan()?;
    let mut as_json = Vec::new();
    let mut outcome = Outcome::Fine;
    for (n, typed) in ids.iter().enumerate() {
        if n > 0 && format == Format::Text {
            c.out.blank()?;
        }
        let id = plan.canonical(typed).unwrap_or_else(|| ItemId::from(typed.as_str()));
        match (plan.get(&id), plan.archived().get(&id)) {
            (Some(item), _) if format == Format::Json => as_json.push(ShownAny::Here(Box::new(item_json(&plan, item)))),
            (Some(item), _) => show_item(c, &plan, item)?,
            (None, Some(place)) => {
                let front = archive::archived_header(&plan, place).unwrap_or_default();
                let path = export::path_in_repository(&plan, &format!("{}/{place}", hark_core::format::place::ARCHIVE));
                if format == Format::Json {
                    as_json.push(ShownAny::Archived(ShownArchived {
                        id: id.clone(),
                        title: front.title,
                        kind: front.kind,
                        status: front.status,
                        archived: true,
                        path,
                    }));
                    continue;
                }
                c.out.text(format!("{id}  {}", front.title))?;
                let status = front.status.unwrap_or_default();
                c.out
                    .line(Line::plain("    ").with(Style::DIM, format!("archived, {status}, {path}")))?;
                c.out
                    .text(format!("    to work with it again: {NAME} unarchive {id}"))?;
            }
            (None, None) => {
                c.err.error(format!("no item {id}"))?;
                outcome = Outcome::Wrong;
            }
        }
    }
    match as_json.as_slice() {
        [] => {}
        [only] if ids.len() == 1 => json_out(c, fields, only)?,
        all => json_out(c, fields, &all)?,
    }
    Ok(outcome)
}

/// The commits that mention an item, with the plan's branches read meanwhile: each is git at work.
fn commits(plan: &Plan, item: &Item) -> Vec<Mention> {
    rayon::join(
        || plan.history.mentions(plan.known(), &item.id, COMMITS),
        || plan.branches(),
    )
    .0
}

fn item_json<'p>(plan: &'p Plan, item: &'p Item) -> Shown<'p> {
    let ids = |items: Vec<&'p Item>| items.into_iter().map(|i| &i.id).collect();
    let branches = plan.branches();
    read_begun(plan, [item].into_iter());
    Shown {
        item: export::item(plan, item),
        archived: false,
        blocks: ids(plan.blocks(item)),
        ancestors: ids(plan.ancestors(item)),
        branches: branches
            .into_iter()
            .flat_map(|b| b.for_item(&item.id))
            .map(|b| BranchOf {
                name: b.name.clone(),
                merged: b.merged,
            })
            .collect(),
        commits: commits(plan, item),
        body: plan.body(item),
    }
}

/// What a roll-up comes to, in words.
fn show_item(c: &mut Context, plan: &Plan, item: &Item) -> Result<()> {
    let field = |name: &str, warn: bool, value: String| {
        Line::plain(format!("    {name}: ")).with(if warn { Style::WRONG } else { Style::PLAIN }, value)
    };
    read_begun(plan, [item].into_iter());
    c.out.line(line(plan, item, ""))?;
    let path = export::path_in_repository(plan, &item.place);
    c.out
        .line(Line::plain("    ").with(Style::DIM, format!("{}, {}, {path}", item.kind, item.status)))?;
    let ancestors = plan.ancestors(item);
    if !ancestors.is_empty() {
        let trail = text::join(ancestors.iter().rev().map(|a| format!("{} {}", a.id, a.shown())), " › ");
        c.out.line(field("in", false, trail))?;
    }
    if let Some(estimate) = &item.estimate {
        let over = if estimate.over(&plan.week) {
            " (over its estimate)"
        } else {
            ""
        };
        let text = format!(
            "{} left of {}{over}",
            plan.week.show(estimate.left(item.status, &plan.week)),
            estimate.raw_total
        );
        c.out
            .line(field("estimate", estimate.over(&plan.week) && item.is_open(), text))?;
    }
    if let Some(said) = plan.rollup(item).and_then(|r| r.describe(&plan.week)) {
        c.out.line(field("children", false, said))?;
    }
    if let Some(elsewhere) = plan.elsewhere(item) {
        c.out.line(field("elsewhere", false, elsewhere.describe(plan)))?;
    }
    if let Some((due, from)) = plan.effective_due(item) {
        let overdue = plan.is_overdue(item);
        let from = if from.row == item.row {
            String::new()
        } else {
            format!(" (from {})", from.id)
        };
        c.out.line(field(
            "due",
            overdue,
            format!("{due}{from}{}", if overdue { ", overdue" } else { "" }),
        ))?;
    }
    if item.started.is_some() || item.finished.is_some() {
        c.out
            .line(Line::plain("    ").with(Style::DIM, dates(&plan.week, item)))?;
    }
    if item.status == Status::HandedOff
        && let Some(how) = handoffs::handed(plan, &[item]).pop()
        && !how.words().is_empty()
    {
        c.out.line(field("handed off", false, how.words()))?;
    }
    if let Some(of) = &item.duplicate {
        c.out.line(field("duplicate of", false, named(plan, of)))?;
    }
    let people = people_line(item);
    if !people.is_empty() {
        c.out.line(field("people", false, people))?;
    }
    let teams = teams_line(plan, item);
    if !teams.is_empty() {
        c.out.line(field("teams", false, teams))?;
    }
    let branches: Vec<_> = plan.branches().into_iter().flat_map(|b| b.for_item(&item.id)).collect();
    let asked = if item.is_open() && branches.iter().any(|b| b.merged) {
        questions::perhaps_done(plan)
    } else {
        Vec::new()
    };
    for branch in branches {
        let how = branch
            .items
            .get(&item.id)
            .map(|h| super::branch::how(*h))
            .unwrap_or_default();
        let mut row = Line::plain("    branch: ")
            .with(Style::BOLD, &branch.name)
            .and("  ")
            .with(Style::DIM, format!("{}, {how}", branch.state(&plan.zone)));
        if asked.iter().any(|(i, b)| i.row == item.row && *b == branch.name) {
            row = row
                .and("  ")
                .with(Style::WARNING, format!("merged: done? {NAME} status done {}", item.id));
        }
        c.out.line(row)?;
    }
    let requires = plan.requires(item);
    let waiting = plan.waiting(item);
    if !requires.is_empty() || !waiting.is_empty() {
        c.out.heading("Requires", "")?;
        requires.iter().try_for_each(|r| c.out.line(line(plan, r, "    ")))?;
        waiting
            .iter()
            .try_for_each(|w| c.out.line(Line::plain("    ").join(render::waiting(plan, w, item))))?;
    }
    let blocks = plan.blocks(item);
    if !blocks.is_empty() {
        c.out.heading("Blocks", "")?;
        blocks.iter().try_for_each(|b| c.out.line(line(plan, b, "    ")))?;
    }
    if item.has_children() {
        c.out.heading("Children", "")?;
        plan.children_in_order(item)
            .try_for_each(|i| c.out.line(line(plan, i, "    ")))?;
    } else if item.is_milestone() {
        c.out.heading("Children", "")?;
        c.out.line(Line::plain("    ").with(Style::DIM, "none yet"))?;
    }
    let commits = commits(plan, item);
    if !commits.is_empty() {
        c.out.heading("Commits", "")?;
        commits
            .iter()
            .try_for_each(|m| c.out.text(format!("    {}", mention_line(m, true))))?;
    }
    let words = parse::words_of(&plan.body(item));
    if !words.is_empty() {
        c.out.heading("Text", "")?;
        c.out.quoted(&words)?;
    }
    Ok(())
}

fn role_heading(role: Role) -> &'static str {
    match role {
        Role::Assignee => "Assigned",
        Role::Owner => "Owned",
        Role::Mentioned => "Mentioned in",
        Role::Watcher => "Watching",
    }
}

pub(super) fn mine(c: &mut Context, args: &MineArgs) -> Result<Outcome> {
    let plan = c.valid_plan()?;
    let handle = match args.who.as_ref().or(args.also_who.as_ref()) {
        Some(who) => ops::person(&plan, who)?,
        None => plan.me().map_err(|why| CliError::Said(why.to_string()))?,
    };
    let person = plan
        .people
        .as_ref()
        .and_then(|p| p.get(&handle))
        .cloned()
        .unwrap_or_default();
    plan.begun_on_branches(); // which can hand it to them too
    let mut groups = plan.involving(&handle, args.all);
    let mut handed: Vec<&Item> = Vec::new();
    for items in groups.values_mut() {
        let (theirs, others) = items.iter().partition(|i| plan.is_handed_to(i, &handle));
        *items = others;
        handed.extend::<Vec<&Item>>(theirs);
    }
    let commits = plan.history.authored_by(&person.emails, args.days, COMMITS, &plan.zone);
    if handed.is_empty() && groups.values().all(Vec::is_empty) && commits.is_empty() {
        c.out.text(format!(
            "nothing {}involves {handle}",
            if args.all { "" } else { "open " }
        ))?;
        return Ok(Outcome::Fine);
    }
    c.out.line(Line::styled(Style::BOLD, person.label()))?;
    // -n and --all go together here: --all also says which.
    let cap = args.count.unwrap_or(if args.all { usize::MAX } else { NEXT_SHOWN });
    if !handed.is_empty() {
        c.out.heading("Handed over", format!(" ({})", handed.len()))?;
        let shown = handed.get(..cap.min(handed.len())).unwrap_or_default();
        for (item, how) in shown.iter().zip(handoffs::handed(&plan, shown)) {
            c.out.line(render::line(&plan, item, "    ").join(how.line()))?;
        }
        if handed.len() > cap {
            c.out
                .dim(format!("    and {} more: -n N, or --all", handed.len() - cap))?;
        }
    }
    for (role, items) in groups.iter().filter(|(_, items)| !items.is_empty()) {
        c.out.heading(role_heading(*role), format!(" ({})", items.len()))?;
        for item in items.iter().take(cap) {
            let also = text::join(item.involves(&handle).iter().filter(|r| *r != role), ", ");
            let also = if also.is_empty() {
                Line::default()
            } else {
                Line::plain("  ").with(Style::DIM, format!("(also {also})"))
            };
            c.out.line(render::line(&plan, item, "    ").join(also))?;
        }
        if items.len() > cap {
            let more = format!(
                "and {} more: -n N, or --all, which adds finished work",
                items.len() - cap
            );
            c.out.line(Line::plain("    ").with(Style::DIM, more))?;
        }
    }
    if !commits.is_empty() {
        c.out
            .heading("Commits", format!(", the last {} days ({})", args.days, commits.len()))?;
        for m in &commits {
            c.out.line(
                Line::plain("    ")
                    .with(Style::DIM, format!("{}  {}", m.short, m.date))
                    .and(format!("  {}", m.subject)),
            )?;
        }
    }
    Ok(Outcome::Fine)
}
