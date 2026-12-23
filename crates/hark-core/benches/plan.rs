//! How long the work at the heart of every command takes, on plans of 1,000 and 10,000 items:
//! `cargo bench --package hark-tasks-core`, or `just bench`. Each plan is made up in a temporary directory,
//! with milestones over tasks, requirements between them, labels, and bodies with links.
use std::{error::Error, hint::black_box, io, path::Path, sync::Arc};

use criterion::{BatchSize, BenchmarkId, Criterion};
use hark_core::{
    change::three_way::{Marks, merge},
    config::Env,
    format::parse,
    plan::{
        Begun, Plan,
        query::Query,
        search::{In, Words},
    },
    storage::files,
};
use tempfile::TempDir;

const SIZES: [usize; 2] = [1_000, 10_000];
const LABELS: [&str; 6] = ["net", "offline", "storage", "mobile", "sync", "ui"];
const WORDS: [&str; 12] = [
    "download", "queue", "retries", "partial", "resume", "player", "screen", "sync", "account", "storage", "quota",
    "feed",
];

/// The one at `n`, starting over after the last.
fn pick(from: &[&'static str], n: usize) -> &'static str {
    from.iter()
        .cycle()
        .nth(n % from.len().max(1))
        .copied()
        .unwrap_or_default()
}

/// The text of item `n` (from 1): every tenth a milestone over the nine after it, and each task but the
/// first under a milestone requiring the one before it.
fn item(n: usize) -> (String, String) {
    let id = format!("T{n:05X}");
    let milestone = n % 10 == 1;
    let title = format!("{} {} {n}", pick(&WORDS, n), pick(&WORDS, n * 7));
    let mut front = format!("id: {id}\ntitle: {title}\n");
    if milestone {
        front.push_str("kind: milestone\nstatus: todo\n");
    } else {
        let parent = n - (n - 1) % 10;
        let status = pick(&["todo", "todo", "in-progress", "done"], n);
        front += &format!("kind: task\nstatus: {status}\nparent: T{parent:05X}\n");
        if n % 10 > 2 {
            front += &format!("requires: [T{:05X}]\n", n - 1);
        }
        front += &format!("labels: [{}]\nestimate: {{total: {}d}}\n", pick(&LABELS, n), n % 5 + 1);
    }
    let mut body = format!("# {id}: {title}\n\n");
    for line in 0..6 {
        let words: Vec<&str> = (0..14).map(|w| pick(&WORDS, n + line * 3 + w)).collect();
        body += &format!("{}.\n", words.join(" "));
    }
    if !milestone && n % 10 > 2 {
        body += &format!("\n## Links\n\n- Requires: [T{0:05X}: before](T{0:05X}-x.md)\n", n - 1);
    }
    let place = format!("tasks/{:03X}/{id}-x.md", n >> 8);
    (place, format!("---\n{front}---\n\n{body}"))
}

fn made(size: usize) -> io::Result<TempDir> {
    let dir = TempDir::new()?;
    let plan = dir.path().join(".plan");
    for n in 1..=size {
        let (place, text) = item(n);
        files::write_own(&plan.join(place), text.as_bytes())?;
    }
    Ok(dir)
}

fn env() -> Arc<Env> {
    let mut env = Env::from_process();
    env.config = Some("".into()); // none of yours
    env.me = Some("ana".to_owned());
    env.today = Some(jiff::civil::date(2027, 1, 4));
    Arc::new(env)
}

fn load(root: &Path, env: &Arc<Env>) -> Plan {
    Plan::load(&root.join(".plan"), env)
}

fn plans(c: &mut Criterion) -> Result<(), Box<dyn Error>> {
    let env = env();
    for size in SIZES {
        let dir = made(size)?;
        let plan = load(dir.path(), &env);
        assert_eq!(plan.len(), size);
        let mut group = c.benchmark_group(format!("{size} items"));
        group.sample_size(if size > 5_000 { 20 } else { 50 });
        group.bench_function("load", |b| b.iter(|| black_box(load(dir.path(), &env))));
        // Most of the checking is done as it loads; where links lead is checked once something asks.
        group.bench_function("load and check", |b| {
            b.iter(|| black_box(load(dir.path(), &env).full_report()))
        });
        group.bench_function("next", |b| {
            b.iter(|| black_box(plan.work_lists(Some("ana"), &Begun::new()).ready.len()))
        });
        let query: Query = "label:net is:open -is:blocked".parse()?;
        group.bench_function("query", |b| {
            b.iter(|| {
                let matcher = query.matcher(&plan);
                black_box(plan.items().filter(|i| matcher.matches(i)).count())
            })
        });
        let words = Words::new("download queue");
        group.bench_function("search titles", |b| {
            b.iter(|| black_box(words.search(&plan, In::Titles, |_| true).len()))
        });
        group.bench_function("search everything", |b| {
            b.iter(|| black_box(words.search(&plan, In::Everything, |_| true).len()))
        });
        group.finish();
    }
    Ok(())
}

fn texts(c: &mut Criterion) {
    let (_, text) = item(23);
    c.bench_function("parse one item", |b| {
        b.iter(|| black_box(parse::split(black_box(&text)).is_ok()))
    });

    // Two people's changes to one long item, in different places.
    let base: String = (0..400).map(|n| format!("line {n} of a long body\n")).collect();
    let ours = base.replacen("line 40 ", "line 40, changed here, ", 1);
    let theirs = base.replacen("line 360 ", "line 360, changed there, ", 1);
    let marks = Marks {
        size: 7,
        ours: "ours",
        theirs: "theirs",
    };
    let mut group = c.benchmark_group("merge");
    for (name, theirs) in [("apart", theirs.as_str()), ("same", ours.as_str())] {
        group.bench_with_input(BenchmarkId::new("400 lines", name), &theirs, |b, theirs| {
            b.iter(|| black_box(merge(base.as_bytes(), ours.as_bytes(), theirs.as_bytes(), &marks)))
        });
    }
    group.finish();

    let mut group = c.benchmark_group("1000 items");
    let env = env();
    group.bench_function("load, made anew", |b| {
        b.iter_batched(
            || made(1_000),
            |dir| black_box(dir.map(|d| load(d.path(), &env).len())),
            BatchSize::PerIteration,
        )
    });
    group.finish();
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut c = Criterion::default().configure_from_args();
    plans(&mut c)?;
    texts(&mut c);
    c.final_summary();
    Ok(())
}
