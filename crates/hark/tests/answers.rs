//! What the program works out of a plan: against answers worked out by hand, and, for random plans, by a
//! small model written from docs/format.md alone. The model is as plain as it can be, and slow: it shares
//! no code or idea with the program, so that one mistake can't be in both.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    sync::Arc,
};

use common::Repo;
use hark_core::{
    change::archive,
    config::{Env, Workers},
    format::units::Rollup,
    plan::{Plan, schedule::build},
};
use jiff::civil::{Date, date};

const TODAY: Date = date(2026, 12, 16); // a Wednesday

fn load(repo: &Repo) -> Plan {
    let mut plan = Plan::load(&repo.plan(), &Arc::new(Env::default()));
    plan.today = TODAY;
    plan
}

fn ids<'p>(items: impl IntoIterator<Item = &'p hark_core::plan::Item>) -> Vec<String> {
    items.into_iter().map(|i| i.id.to_string()).collect()
}

/// Total and remaining hours, and how many tasks have no estimate and decisions no answer.
type Sum = (f64, f64, usize, usize);

fn sum(rollup: Option<Rollup>) -> Option<Sum> {
    rollup.map(|r| (r.total.0, r.left.0, r.unestimated, r.decisions))
}

/// Three levels of them, where a parent's own estimate gives way to its children's as soon as one of those
/// has one.
#[test]
fn estimates_add_up_from_the_bottom() {
    let repo = Repo::new();
    let item = |id, kind: &str, more: &str| drop(repo.item(id, &format!("title: {id}\nkind: {kind}\n{more}"), ""));
    item("T00001", "milestone", "status: todo");
    item(
        "T00002",
        "task",
        "status: in-progress\nparent: T00001\nestimate: {total: 5d}",
    ); // 40 h, but its children say 12
    item(
        "T00003",
        "task",
        "status: in-progress\nparent: T00002\nestimate: {total: 1d, remaining: 2h}",
    );
    item("T00004", "task", "status: done\nparent: T00002\nestimate: {total: 4h}");
    item("T00005", "task", "status: todo\nparent: T00002");
    item("T00006", "task", "status: todo\nparent: T00001\nestimate: {total: 2d}"); // its child says nothing, so this holds
    item("T00007", "task", "status: todo\nparent: T00006");
    item("T00008", "decision", "status: todo\nparent: T00001");
    item(
        "T00009",
        "task",
        "status: dropped\nparent: T00001\nestimate: {total: 9d}",
    );
    let plan = load(&repo);
    let of = |id: &str| sum(plan.rollup(plan.get(id).unwrap()));
    assert_eq!(of("T00002"), Some((12.0, 2.0, 1, 0)));
    assert_eq!(of("T00006"), Some((0.0, 0.0, 1, 0)));
    assert_eq!(of("T00001"), Some((28.0, 18.0, 1, 1)));
    assert_eq!(of("T00003"), None);
}

/// A requirement holds back only the item that has it: what's under that item can be done before it, and the item
/// can't be done before them.
#[test]
fn a_requirement_holds_back_only_what_has_it() {
    let repo = Repo::new();
    let item = |id, kind: &str, more: &str| drop(repo.item(id, &format!("title: {id}\nkind: {kind}\n{more}"), ""));
    item("T00001", "task", "status: in-progress");
    item("T00002", "milestone", "status: todo\nrequires: [T00001]");
    item("T00003", "task", "status: todo\nparent: T00002");
    item("T00004", "task", "status: todo");
    item("T00005", "task", "status: done");
    item("T00006", "task", "status: todo\nrequires: [T00005]");
    item("T00007", "task", "status: todo\nrequires: [T00004]");
    item("T00008", "task", "status: todo\nparent: T00003");
    let plan = load(&repo);
    assert_eq!(
        ids(plan.ready(None).iter().map(|r| r.item)),
        ["T00004", "T00006", "T00008"]
    );
    let blocked: Vec<_> = plan
        .items()
        .filter(|i| !plan.blockers(i).is_empty())
        .map(|i| i.id.to_string())
        .collect();
    assert_eq!(blocked, ["T00002", "T00007"]);
    assert!(plan.requires(plan.get("T00008").unwrap()).is_empty());
}

// -- random plans -----------------------------------------------------------------------------------

/// Numbers that are the same each time.
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % u64::try_from(n).unwrap()).unwrap()
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn one<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())]
    }
}

/// What a thing waits for from outside the plan: when that's expected, or a hold ends, if there's a day.
#[derive(Debug, Clone, Copy)]
enum Wait {
    Event(Option<Date>),
    Hold(Option<Date>),
}

impl Wait {
    /// A hold ends on its day. An event is over once someone says so, and not before.
    fn is_over(self) -> bool {
        matches!(self, Wait::Hold(Some(until)) if until <= TODAY)
    }
}

#[derive(Debug, Clone)]
struct Thing {
    kind: &'static str,
    status: &'static str,
    parent: Option<usize>,
    requires: BTreeSet<usize>,
    waits: Vec<Wait>,
    total: Option<(&'static str, f64)>,
    left: Option<(&'static str, f64)>,
    impact: Option<&'static str>,
    due: Option<Date>,
}

impl Thing {
    fn live(&self) -> bool {
        self.status != "dropped"
    }

    fn open(&self) -> bool {
        matches!(self.status, "todo" | "in-progress" | "handed-off")
    }
}

/// Things by the number in their ids.
type World = BTreeMap<usize, Thing>;

fn id(n: usize) -> String {
    format!("T{n:05X}")
}

fn above(world: &World, n: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut at = world[&n].parent;
    while let Some(parent) = at {
        out.push(parent);
        at = world[&parent].parent;
    }
    out
}

fn under(world: &World, n: usize) -> Vec<usize> {
    world
        .keys()
        .copied()
        .filter(|m| above(world, *m).contains(&n))
        .collect()
}

/// What it requires, itself or through what it's under.
/// What it requires: its own, and nothing from above it.
fn needs(world: &World, n: usize) -> BTreeSet<usize> {
    world[&n].requires.clone()
}

/// What must be finished before it can be: what it needs, and but for a decision, what's under it.
fn first(world: &World, n: usize) -> BTreeSet<usize> {
    let under = if world[&n].kind == "decision" {
        Vec::new()
    } else {
        under(world, n)
    };
    needs(world, n).into_iter().chain(under).collect()
}

/// What a thing waits for still: what's its own, and the holds on what it's under.
fn waits(world: &World, n: usize) -> Vec<Wait> {
    let own = world[&n].waits.iter().copied();
    let above = above(world, n).into_iter().flat_map(|m| world[&m].waits.clone());
    let holds = above.filter(|w| matches!(w, Wait::Hold(_)));
    own.chain(holds).filter(|w| !w.is_over()).collect()
}

/// Whether it, or anything that has to come before it, waits with no day to go by.
fn has_no_day(world: &World, n: usize) -> bool {
    let own = waits(world, n);
    own.iter().any(|w| matches!(w, Wait::Event(None) | Wait::Hold(None)))
        || first(world, n).iter().any(|m| world[m].open() && has_no_day(world, *m))
}

fn goes_round(world: &World) -> bool {
    let mut done: BTreeSet<usize> = BTreeSet::new();
    loop {
        let next: Vec<usize> = world
            .keys()
            .copied()
            .filter(|n| !done.contains(n) && first(world, *n).is_subset(&done))
            .collect();
        if next.is_empty() {
            return done.len() < world.len();
        }
        done.extend(next);
    }
}

fn world(dice: &mut Dice) -> World {
    const SIZES: [(&str, f64); 7] = [
        ("1h", 1.0),
        ("4h", 4.0),
        ("1d", 8.0),
        ("1.5d", 12.0),
        ("2d", 16.0),
        ("1w", 40.0),
        ("1d4h", 12.0),
    ];
    const LEFT: [(&str, f64); 4] = [("0h", 0.0), ("1d", 8.0), ("4h", 4.0), ("2d", 16.0)];
    let mut world = World::new();
    for _ in 0..3 + dice.below(13) {
        let kind = dice.one(&["task", "task", "task", "task", "milestone", "milestone", "decision"]);
        let may_hold: &[&str] = if kind == "milestone" {
            &["milestone", "decision"]
        } else {
            &["milestone", "task", "decision"]
        };
        let parents: Vec<usize> = world
            .iter()
            .filter(|(_, t): &(_, &Thing)| may_hold.contains(&t.kind))
            .map(|(n, _)| *n)
            .collect();
        let thing = Thing {
            kind,
            status: "todo",
            parent: (!parents.is_empty() && dice.chance(75)).then(|| dice.one(&parents)),
            requires: BTreeSet::new(),
            waits: Vec::new(),
            total: dice.chance(55).then(|| dice.one(&SIZES)),
            left: dice.chance(40).then(|| dice.one(&LEFT)),
            impact: dice.chance(50).then(|| dice.one(&["XS", "S", "M", "L", "XL"])),
            due: dice
                .chance(35)
                .then(|| TODAY.saturating_add(jiff::Span::new().days(i64::try_from(dice.below(28)).unwrap() - 3))),
        };
        let free: Vec<usize> = (1..=0x300).filter(|n| !world.contains_key(n)).collect();
        world.insert(dice.one(&free), thing);
    }
    let all: Vec<usize> = world.keys().copied().collect();
    for _ in 0..dice.below(12) {
        let (a, b) = (dice.one(&all), dice.one(&all));
        if a == b
            || above(&world, a).contains(&b)
            || above(&world, b).contains(&a)
            || !world.get_mut(&a).unwrap().requires.insert(b)
        {
            continue;
        }
        if goes_round(&world) {
            world.get_mut(&a).unwrap().requires.remove(&b);
        }
    }
    for n in &all {
        let needed = world.values().any(|t| t.requires.contains(n));
        let status = match dice.below(100) {
            0..12 if !needed && under(&world, *n).is_empty() => "dropped",
            12..30 => "in-progress",
            _ => "todo",
        };
        world.get_mut(n).unwrap().status = status;
    }
    // What's finished has everything before it finished.
    for n in all.iter().chain(&all).chain(&all) {
        let over = first(&world, *n).iter().all(|m| !world[m].open());
        if world[n].open() && world[n].kind != "decision" && over && dice.chance(45) {
            world.get_mut(n).unwrap().status = "done";
        }
    }
    for thing in world.values_mut().filter(|t| t.open()) {
        if thing.kind == "task" && thing.status == "in-progress" && dice.chance(35) {
            thing.status = "handed-off";
        }
        for _ in 0..2 {
            if dice.chance(8) {
                let days = i64::try_from(dice.below(11)).unwrap() - 3;
                let day = dice
                    .chance(60)
                    .then(|| TODAY.saturating_add(jiff::Span::new().days(days)));
                thing.waits.push(dice.one(&[Wait::Event(day), Wait::Hold(day)]));
            }
        }
    }
    world
}

fn written(world: &World) -> Repo {
    let repo = Repo::new();
    repo.write(".plan/people.yml", "ana: {}\n");
    for (n, t) in world {
        let mut front = format!("title: Thing {n}\nkind: {}\nstatus: {}", t.kind, t.status);
        if let Some(parent) = t.parent {
            front += &format!("\nparent: {}", id(parent));
        }
        if t.status == "handed-off" {
            front += "\nassignees: [ana]";
        }
        let mut body = String::new();
        let day = |name: &str, day: &Option<Date>| day.map(|d| format!(", {name}: {d}")).unwrap_or_default();
        let waits = t.waits.iter().enumerate().map(|(n, w)| match w {
            Wait::Event(expected) => format!("event: {{what: part {n}{}}}", day("expected", expected)),
            Wait::Hold(until) => format!("hold: {{why: budget {n}{}}}", day("until", until)),
        });
        let all: Vec<String> = t.requires.iter().map(|r| id(*r)).chain(waits).collect();
        if !all.is_empty() {
            front += &format!("\nrequires: [{}]", all.join(", "));
        }
        if !t.requires.is_empty() {
            let links: Vec<String> = t
                .requires
                .iter()
                .map(|r| format!("[{}: Thing {r}](../{:03X}/{}-x.md)", id(*r), r >> 8, id(*r)))
                .collect();
            body = format!("\n## Links\n\n- Requires: {}\n", links.join(", "));
        }
        if let Some(impact) = t.impact {
            front += &format!("\nimpact: {impact}");
        }
        if let Some((total, _)) = t.total {
            let left = t.left.map(|(l, _)| format!(", remaining: {l}")).unwrap_or_default();
            front += &format!("\nestimate: {{total: {total}{left}}}");
        }
        if let Some(due) = t.due {
            front += &format!("\ndue: {due}");
        }
        repo.item(&id(*n), &front, &body);
    }
    repo
}

/// How much it matters, where none said is as much as M.
fn mass(t: &Thing) -> f64 {
    match t.impact {
        Some("XS") => 1.0,
        Some("S") => 2.0,
        Some("L") => 8.0,
        Some("XL") => 16.0,
        _ => 4.0,
    }
}

/// The greatest mass among it and all that waits for it, half of the next, a quarter of the one after, and so on.
fn gravity(world: &World, n: usize) -> f64 {
    let mut all = BTreeSet::from([n]);
    loop {
        let more: Vec<usize> = world
            .iter()
            .filter(|(m, t)| t.open() && !all.contains(m) && t.requires.iter().any(|r| all.contains(r)))
            .map(|(m, _)| *m)
            .collect();
        if more.is_empty() {
            break;
        }
        all.extend(more);
    }
    let mut masses: Vec<f64> = all.iter().map(|m| mass(&world[m])).collect();
    masses.sort_by(|a, b| b.total_cmp(a));
    masses.iter().rev().fold(0.0, |sum, m| m + sum / 2.0)
}

/// Hours left on it, more than any if nobody has said.
fn left(world: &World, n: usize) -> f64 {
    let t = &world[&n];
    match (rolled(world, n), t.total) {
        (Some((sum, true)), _) => sum.1,
        (_, Some(_)) if !t.open() => 0.0,
        (_, Some((_, total))) => t.left.map_or(total, |(_, l)| l),
        _ => f64::INFINITY,
    }
}

/// The sum over what's under it, and whether anything there has an estimate.
fn rolled(world: &World, n: usize) -> Option<(Sum, bool)> {
    let under = world.iter().filter(|(_, t)| t.parent == Some(n) && t.live());
    let each = under.map(|(m, t)| {
        let own = t.total.map(|(_, total)| {
            let left = if t.status == "done" {
                0.0
            } else {
                t.left.map_or(total, |(_, l)| l)
            };
            ((total, left, 0, 0), true)
        });
        match (rolled(world, *m), own) {
            (Some((sum, true)), _) => (sum, true),
            (_, Some(own)) => own,
            (Some(sum), None) => sum,
            (None, None) if !t.open() => ((0.0, 0.0, 0, 0), false),
            (None, None) if t.kind == "decision" => ((0.0, 0.0, 0, 1), false),
            (None, None) => ((0.0, 0.0, 1, 0), false),
        }
    });
    each.reduce(|(a, x), (b, y)| ((a.0 + b.0, a.1 + b.1, a.2 + b.2, a.3 + b.3), x || y))
}

#[test]
fn random_plans_say_what_the_model_says() {
    for seed in 1..=400_u64 {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let world = world(&mut dice);
        let repo = written(&world);
        let plan = load(&repo);
        let wrong = plan.full_report().errors();
        assert!(wrong.is_empty(), "seed {seed}: {wrong:?}");

        let blocked = |n: usize| needs(&world, n).iter().any(|r| world[r].open());
        let childless = |n: usize| !world.values().any(|t| t.parent == Some(n) && t.open());
        let is_waiting = |n: usize| !waits(&world, n).is_empty();
        let is_shelved = |n: usize| waits(&world, n).iter().any(|w| matches!(w, Wait::Hold(None)));
        let due = |n: usize| {
            above(&world, n)
                .into_iter()
                .chain([n])
                .filter_map(|m| world[&m].due)
                .min()
        };
        for (n, t) in &world {
            let item = plan.get(&id(*n)).unwrap();
            assert_eq!(
                sum(plan.rollup(item)),
                rolled(&world, *n).map(|(s, _)| s),
                "seed {seed}: the sum under {}",
                item.id
            );
            assert_eq!(
                plan.effective_due(item).map(|(d, _)| d),
                due(*n),
                "seed {seed}: when {} is due",
                item.id
            );
            assert_eq!(
                plan.is_overdue(item),
                t.open() && due(*n).is_some_and(|d| d < TODAY) && !is_shelved(*n),
                "seed {seed}: {} overdue",
                item.id
            );
            if t.status == "todo" {
                assert_eq!(
                    !plan.blockers(item).is_empty(),
                    blocked(*n),
                    "seed {seed}: {} blocked",
                    item.id
                );
                let is_blocked = blocked(*n) || is_waiting(*n);
                assert_eq!(plan.is_blocked(item), is_blocked, "seed {seed}: {} waits", item.id);
            }
            if t.open() {
                assert_eq!(plan.is_waiting(item), is_waiting(*n), "seed {seed}: {} waits", item.id);
                assert_eq!(
                    plan.is_shelved(item),
                    is_shelved(*n),
                    "seed {seed}: {} shelved",
                    item.id
                );
            }
        }

        // Nothing is begun before what it waits for is over, and what has no day to go by has no date.
        let made = build(&plan, Workers::Assigned);
        let row = |n: usize| plan.get(&id(n)).unwrap().row;
        for n in world.keys().copied().filter(|n| world[n].open()) {
            assert_eq!(
                made.likely(row(n)).is_none(),
                has_no_day(&world, n),
                "seed {seed}: whether {} has a date",
                id(n)
            );
            let Some(bar) = made.bars.get(&row(n)) else {
                continue;
            };
            let begins = made.ends_on(bar.start + 0.01);
            for wait in waits(&world, n) {
                let can = match wait {
                    Wait::Event(Some(expected)) => begins > expected,
                    Wait::Hold(Some(until)) => begins >= until,
                    _ => false,
                };
                assert!(can, "seed {seed}: {} begins on {begins}, with {wait:?}", id(n));
            }
            // A decision can be settled with what's under it still to do.
            let is_first = |m: &usize| world[m].open() && (world[m].kind != "decision" || childless(*m));
            for before in needs(&world, n).into_iter().filter(is_first) {
                let (_, end) = made.extent(row(before)).unwrap();
                assert!(end <= bar.start + 1e-9, "seed {seed}: {} before {}", id(n), id(before));
            }
        }

        // The plan's order: each time, of those with everything before them placed, the one that
        // matters most, then the least work of those that say so, then the first by id.
        let mut order: Vec<usize> = Vec::new();
        let live: Vec<usize> = world.iter().filter(|(_, t)| t.live()).map(|(n, _)| *n).collect();
        while order.len() < live.len() {
            let can = |n: &&usize| {
                !order.contains(n) && first(&world, **n).iter().all(|m| order.contains(m) || !world[m].live())
            };
            let worth = |n: usize| {
                let size = world[&n].impact.map_or(f64::INFINITY, |_| left(&world, n));
                (-mass(&world[&n]), size)
            };
            let next = *live
                .iter()
                .filter(can)
                .min_by(|a, b| worth(**a).partial_cmp(&worth(**b)).unwrap().then(a.cmp(b)))
                .unwrap();
            order.push(next);
        }
        let mut ready: Vec<usize> = order
            .iter()
            .copied()
            .filter(|n| {
                world[n].kind == "task" && world[n].status == "todo" && !blocked(*n) && !is_waiting(*n) && childless(*n)
            })
            .collect();
        // Those alike in all of it stay in the plan's order.
        let early = |n: usize| {
            let over = above(&world, n).into_iter().filter(|m| world[m].kind == "milestone");
            over.flat_map(|m| world[&m].requires.clone())
                .any(|r| world[&r].kind == "milestone" && world[&r].open())
        };
        let begun = |n: usize| {
            above(&world, n)
                .iter()
                .any(|m| matches!(world[m].status, "in-progress" | "handed-off"))
        };
        let turn = |n: usize| {
            let gravity = -gravity(&world, n);
            let due = due(n).unwrap_or(Date::MAX);
            (early(n), !begun(n), gravity, due, left(&world, n))
        };
        ready.sort_by(|a, b| turn(*a).partial_cmp(&turn(*b)).unwrap());
        assert_eq!(
            ids(plan.ready(None).iter().map(|r| r.item)),
            ready.into_iter().map(id).collect::<Vec<_>>(),
            "seed {seed}: ready"
        );

        // A tree is archived whole, once nothing in it is open and nothing open needs any of it.
        let top = |n: usize| above(&world, n).last().copied().unwrap_or(n);
        let open = || world.iter().filter(|(_, t)| t.open()).map(|(n, _)| *n);
        let staying: BTreeSet<usize> = open().chain(open().flat_map(|n| needs(&world, n))).map(top).collect();
        let going: BTreeSet<String> = world
            .keys()
            .copied()
            .filter(|n| !staying.contains(&top(*n)))
            .map(id)
            .collect();
        assert_eq!(
            ids(archive::archivable_items(&plan))
                .into_iter()
                .collect::<BTreeSet<_>>(),
            going,
            "seed {seed}: to archive"
        );
        fs::remove_dir_all(repo.plan()).unwrap();
    }
}
