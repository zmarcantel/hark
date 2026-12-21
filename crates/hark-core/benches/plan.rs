//! How long the work at the heart of every command takes, on plans of 1,000 and 10,000 items:
//! `cargo bench --package hark-tasks-core`, or `just bench`. Each plan is made up in a temporary directory,
//! with milestones over tasks, requirements between them, labels, and bodies with links.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::{fmt::Write as _, fs, hint::black_box, path::Path, sync::Arc};

use criterion::{BatchSize, BenchmarkId, Criterion, criterion_group, criterion_main};
use hark_core::{
    change::three_way::{Marks, merge},
    config::Env,
    format::parse,
    plan::{
        Plan,
        query::Query,
        search::{In, Words},
    },
};
use tempfile::TempDir;

const SIZES: [usize; 2] = [1_000, 10_000];
const LABELS: [&str; 6] = ["net", "offline", "storage", "mobile", "sync", "ui"];
const WORDS: [&str; 12] = [
    "download", "queue", "retries", "partial", "resume", "player", "screen", "sync", "account", "storage", "quota",
    "feed",
];

/// The text of item `n` (from 1): every tenth a milestone over the nine after it, and each task but the
/// first under a milestone requiring the one before it.
fn item(n: usize) -> (String, String) {
    let id = format!("T{n:05X}");
    let milestone = n % 10 == 1;
    let title = format!("{} {} {n}", WORDS[n % WORDS.len()], WORDS[(n * 7) % WORDS.len()]);
    let mut front = format!("id: {id}\ntitle: {title}\n");
    if milestone {
        front.push_str("kind: milestone\nstatus: todo\n");
    } else {
        let parent = n - (n - 1) % 10;
        let status = ["todo", "todo", "in-progress", "done"][n % 4];
        write!(front, "kind: task\nstatus: {status}\nparent: T{parent:05X}\n").unwrap();
        if n % 10 > 2 {
            writeln!(front, "requires: [T{:05X}]", n - 1).unwrap();
        }
        write!(
            front,
            "labels: [{}]\nestimate: {{total: {}d}}\n",
            LABELS[n % LABELS.len()],
            n % 5 + 1
        )
        .unwrap();
    }
    let mut body = format!("# {id}: {title}\n\n");
    for line in 0..6 {
        let words: Vec<&str> = (0..14).map(|w| WORDS[(n + line * 3 + w) % WORDS.len()]).collect();
        writeln!(body, "{}.", words.join(" ")).unwrap();
    }
    if !milestone && n % 10 > 2 {
        write!(
            body,
            "\n## Links\n\n- Requires: [T{0:05X}: before](T{0:05X}-x.md)\n",
            n - 1
        )
        .unwrap();
    }
    let place = format!("tasks/{:03X}/{id}-x.md", n >> 8);
    (place, format!("---\n{front}---\n\n{body}"))
}

fn made(size: usize) -> TempDir {
    let dir = TempDir::new().unwrap();
    let plan = dir.path().join(".plan");
    for n in 1..=size {
        let (place, text) = item(n);
        let path = plan.join(place);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    dir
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

fn plans(c: &mut Criterion) {
    let env = env();
    for size in SIZES {
        let dir = made(size);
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
            b.iter(|| black_box(plan.work_lists(Some("ana")).ready.len()))
        });
        let query: Query = "label:net is:open -is:blocked".parse().unwrap();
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
}

fn files(c: &mut Criterion) {
    let (_, text) = item(23);
    c.bench_function("parse one item", |b| {
        b.iter(|| black_box(parse::split(black_box(&text)).unwrap()))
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
            |dir| black_box(load(dir.path(), &env).len()),
            BatchSize::PerIteration,
        )
    });
    group.finish();
}

criterion_group!(benches, plans, files);
criterion_main!(benches);
