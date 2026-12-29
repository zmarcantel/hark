//! The commits that mention an item, read from git's history.
//!
//! The history is the record, and what's kept of it is only to be quicker (see `named`). A commit counts if its message names the id as a
//! word anywhere, in a trailer such as `Fixes: T00012` or in prose. When the trailer is one of
//! hark's, it is reported, so a list can show which commit finished the item.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    hash::{BuildHasher, RandomState},
    path::Path,
    sync::OnceLock,
};

use jiff::{Timestamp, civil::Date, tz::TimeZone};
use rayon::prelude::*;

use crate::{
    format::ids::{Ids, id_in_path, split_any_name},
    format::item::ItemId,
    format::place::Place,
    format::place::{ARCHIVE, TASKS},
    git::{self, GitError},
    history::named::{Named, log_of},
    history::{AsOf, History, Known, Mention, Revert, Trailer},
    plan::Overlay,
    storage::files,
    text,
};

/// Between a log's records: NUL, the one character a commit message can't hold; `--format` writes it as
/// %x00, since an argument can't hold it either.
pub(crate) const RECORD: char = '\0';

/// Between a log's fields: something that nobody who wrote a commit could have known to put in it, or they
/// could say that someone else did.
pub fn field() -> &'static str {
    static FIELD: OnceLock<String> = OnceLock::new();
    FIELD.get_or_init(|| format!("\u{1f}{:016x}\u{1f}", RandomState::new().hash_one(0)))
}

/// In a log's format: the message's trailers, as git finds them, one to a line. Everything that reads
/// trailers reads them this way, or through `git interpret-trailers --parse`, which finds the same.
pub(crate) const TRAILERS_FORMAT: &str = "%(trailers:only,unfold)";

/// (name, value) for each trailer in what git printed for TRAILERS_FORMAT, names as written.
pub(crate) fn trailer_lines(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines()
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim(), v.trim()))
}

/// The trailer that can name the commit that an item was seen to hold in, after the item, in lower case.
pub(crate) const VERIFIED: &str = "verified";

/// Whether this could be a commit's hash, or the start of one that's long enough to go by.
pub(crate) fn is_hash(word: &str) -> bool {
    (7..=64).contains(&word.len()) && word.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Each item in what follows `Verified:`, with the commits named after it, as they're written.
fn verified_as_of(ids: &Ids, value: &str) -> Vec<(ItemId, Vec<String>)> {
    let mut out: Vec<(ItemId, Vec<String>)> = Vec::new();
    for word in value.split(|c: char| c == ',' || c.is_whitespace()) {
        if let Some(id) = ids.parse(word) {
            out.push((id, Vec::new()));
        } else if let Some((_, commits)) = out.last_mut().filter(|_| is_hash(word)) {
            commits.push(word.to_owned());
        }
    }
    out
}

/// The commit that this names, if it's HEAD or one that it comes from. `by` is the one there that names it, if any: it
/// most likely comes from that, and there's much less between those two.
pub(crate) fn in_history(root: &Path, commit: &str, by: Option<&str>) -> Option<String> {
    let name = format!("{commit}^{{commit}}");
    let sha = git::output(Some(root), &["rev-parse", "--verify", "--quiet", &name]).ok()?;
    let sha = sha.trim();
    let is_there = by.is_some_and(|by| comes_before(root, sha, by)) || comes_before(root, sha, "HEAD");
    is_there.then(|| sha.to_owned())
}

/// Whether one commit is the other, or one that it comes from.
fn comes_before(root: &Path, commit: &str, other: &str) -> bool {
    git::output(Some(root), &["merge-base", "--is-ancestor", commit, other]).is_ok()
}

/// The commits that say an item was verified as of any of these, each with the id it had then.
pub(crate) fn verifying(root: &Path, named: &Named, ids: &Ids, commits: &[&str]) -> Vec<(String, ItemId)> {
    let field = field();
    let format = format!("--format=%H{field}{TRAILERS_FORMAT}%x00");
    let log = log_of(root, &named.may_verify(), &format).unwrap_or_default();
    let is_one = |named: &String| commits.iter().any(|c| c.starts_with(&named.to_lowercase()));
    let mut out = Vec::new();
    for (sha, said) in log.split(RECORD).filter_map(|r| r.trim_matches('\n').split_once(field)) {
        let verified = trailer_lines(said).filter(|(name, _)| name.eq_ignore_ascii_case(VERIFIED));
        let each = verified.flat_map(|(_, value)| verified_as_of(ids, value));
        let named = each.filter(|(_, commits)| commits.iter().any(is_one));
        out.extend(named.map(|(id, _)| (sha.to_owned(), id)));
    }
    out
}

/// Where every ref and HEAD are: while this stays the same, so do the branches and commits.
pub(crate) fn refs_state(root: &Path) -> String {
    let ask = |args: &[&str]| git::output(Some(root), args).unwrap_or_default();
    ask(&["rev-parse", "HEAD"]) + &ask(&["for-each-ref", "--format=%(refname) %(objectname) %(HEAD)"])
}

fn capitalized(word: &str) -> String {
    let mut letters = word.chars();
    letters
        .next()
        .map(|c| c.to_uppercase().chain(letters.flat_map(char::to_lowercase)).collect())
        .unwrap_or_default()
}

/// The ids a commit message mentions, however they were written.
pub(crate) fn ids_in(ids: &Ids, text: &str) -> BTreeSet<ItemId> {
    ids.mentions(text).into_iter().map(|(_, id)| id).collect()
}

/// The names that the plan's files have had, in HEAD, in these commits, and in all that came before them. What
/// a commit had never changes, so those of HEAD are kept in the clone, and only commits since are read.
struct EverNamed {
    /// One to a line, in order.
    names: String,
}

/// Made again when what's kept changes shape.
const NAMES_FORM: &str = "1";

impl EverNamed {
    fn read(top: &Path, plan_dir: &str, ids: &Ids, commits: &BTreeSet<&str>) -> Result<EverNamed, GitError> {
        let (directory, head) = git::cache_dir_and(top, "HEAD")?;
        let path = directory.join("names.txt");
        let salt = format!("{NAMES_FORM} {} {plan_dir:?} {}", ids.prefix, git::shallow(&directory));
        let kept = fs::read_to_string(&path).unwrap_or_default();
        let mut parts = kept.splitn(3, '\n');
        let (was, tip, names) = (
            parts.next(),
            parts.next().unwrap_or_default(),
            parts.next().unwrap_or_default(),
        );
        let (tip, names) = if was == Some(salt.as_str()) {
            (tip, names)
        } else {
            ("", "")
        };
        let commits: BTreeSet<&str> = commits
            .iter()
            .copied()
            .chain([head.as_str()])
            .filter(|c| *c != tip)
            .collect();
        // The commit that was read up to may be gone, as after a rebase.
        let (names, log) = match added(top, plan_dir, &commits, tip) {
            Err(_) if !tip.is_empty() => ("", added(top, plan_dir, &commits, "")?),
            log => (names, log?),
        };
        let name = |path| Some(str::rsplit(path, '/').next()?).filter(|name| ids.split_name(name).is_some());
        let mut all: BTreeSet<&str> = log.split('\0').filter_map(name).collect();
        if all.is_empty() && head == tip {
            return Ok(EverNamed {
                names: names.to_owned(),
            });
        }
        all.extend(names.lines());
        let names: String = all.iter().flat_map(|name| [name, "\n"]).collect();
        // With nowhere to keep it, as on a read-only disk, it's worked out again each time.
        if head != tip {
            let _ = files::write_own(&path, format!("{salt}\n{head}\n{names}").as_bytes());
        }
        Ok(EverNamed { names })
    }

    fn all(&self) -> impl Iterator<Item = &str> {
        self.names.lines()
    }
}

/// The paths that these commits, and what came before them, added to the plan, after one that's been read: a NUL
/// after each. A merge is compared with its first parent alone: what else it adds came from another, and is among
/// what that added. To compare it with them all takes git many times as long, and finds the same names.
fn added(top: &Path, plan_dir: &str, commits: &BTreeSet<&str>, after: &str) -> Result<String, GitError> {
    if commits.is_empty() {
        return Ok(String::new());
    }
    let mut asked: String = commits.iter().flat_map(|c| [c, "\n"]).collect();
    if !after.is_empty() {
        asked += &format!("^{after}\n");
    }
    let (tasks, archive) = (
        format!(":(literal){plan_dir}/tasks"),
        format!(":(literal){plan_dir}/archive"),
    );
    let how = [
        "--diff-merges=first-parent",
        "--root",
        "--full-history",
        "--name-only",
        "--no-renames",
        "--diff-filter=A",
        "-z",
    ];
    let args: Vec<&str> = ["log", "--stdin", "--format="]
        .into_iter()
        .chain(how)
        .chain(["--", &tasks, &archive])
        .collect();
    git::output_with_env(Some(top), &args, Some(asked.as_bytes()), &git::FETCHING_NOTHING)
}

/// The ids that an item had before, by the names its file was ever added under.
fn former_ids(ever: Option<&EverNamed>, plan: Known<'_>, id: &ItemId) -> BTreeSet<ItemId> {
    let (Some(ever), Some(slug)) = (ever, plan.names.slug_of(id)) else {
        return BTreeSet::new();
    };
    let ending = format!("-{slug}.md");
    let names = ever.all().filter(|name| name.ends_with(&ending));
    let was = names
        .filter(|name| plan.names.id_of(name).as_ref() == Some(id))
        .filter_map(|name| plan.ids.split_name(name));
    was.map(|(was, _)| was.into()).filter(|was| was != id).collect()
}

/// A commit whose message names an item.
struct Naming<'l> {
    made: &'l str,
    sha: &'l str,
    short: &'l str,
    written: &'l str,
    subject: &'l str,
    trailers: &'l str,
    /// Every id in its message.
    ids: BTreeSet<ItemId>,
}

impl<'l> Naming<'l> {
    fn read(ids: &Ids, record: &'l str, field: &str) -> Option<Naming<'l>> {
        let mut parts = record.trim_matches('\n').splitn(7, field);
        let mut next = || parts.next();
        Some(Naming {
            made: next()?,
            sha: next()?,
            short: next()?,
            written: next()?,
            subject: next()?,
            trailers: next()?,
            ids: ids_in(ids, next()?),
        })
    }
}

/// The commits that mention each of these items, newest first, however the id was written, and whichever of its
/// ids it had then. None outside a git repository, or if git isn't installed. A few git calls, however many are asked.
pub fn mentions(
    root: &Path,
    (top, plan_dir): (&Path, &str),
    (history, named): (&dyn History, &Named),
    plan: Known<'_>,
    asked: &[ItemId],
    limit: usize,
) -> Vec<Vec<Mention>> {
    let known: HashSet<String> = plan.config.trailers().into_iter().map(|(name, _)| name).collect();
    let ever = EverNamed::read(top, plan_dir, plan.ids, &BTreeSet::new()).ok();
    let theirs = |id: &ItemId| -> BTreeSet<ItemId> {
        let mut its = former_ids(ever.as_ref(), plan, id);
        its.insert(id.clone());
        its
    };
    let theirs: Vec<BTreeSet<ItemId>> = asked.par_iter().map(theirs).collect();
    let all: BTreeSet<&ItemId> = theirs.iter().flatten().collect();
    let field = field();
    let format = format!("--format=%ct{field}%H{field}%h{field}%at{field}%s{field}{TRAILERS_FORMAT}{field}%B%x00");
    let Ok(out) = log_of(root, &named.naming(&all), &format) else {
        return vec![Vec::new(); asked.len()];
    };
    let records: Vec<Naming<'_>> = out
        .split(RECORD)
        .filter_map(|record| Naming::read(plan.ids, record, field))
        .collect();
    // An id may have been another item's then.
    let ids: Vec<(&str, ItemId)> = records
        .iter()
        .flat_map(|r| r.ids.iter().filter(|id| all.contains(id)).map(|id| (r.sha, id.clone())))
        .collect();
    let mut meant: HashMap<(&str, ItemId), BTreeSet<ItemId>> = HashMap::new();
    for ((sha, was), now) in ids.iter().zip(history.meant(plan, &ids)) {
        if let Some(now) = now {
            meant.entry((sha, now)).or_default().insert(was.clone());
        }
    }
    let as_of = |by: &str, its: &BTreeSet<ItemId>, trailers: &str| -> Vec<AsOf> {
        let verified =
            trailer_lines(trailers).filter(|(name, _)| known.contains(VERIFIED) && name.eq_ignore_ascii_case(VERIFIED));
        let each = verified.flat_map(|(_, value)| verified_as_of(plan.ids, value));
        let commits = each.filter(|(id, _)| its.contains(id)).flat_map(|(_, commits)| commits);
        commits
            .map(|commit| AsOf {
                sha: in_history(root, &commit, Some(by)),
                commit,
            })
            .collect()
    };
    let mention = |record: &Naming<'_>, its: &BTreeSet<ItemId>| {
        let is_its = |(name, value): &(&str, &str)| {
            known.contains(&name.to_lowercase()) && !its.is_disjoint(&ids_in(plan.ids, value))
        };
        let trailer = trailer_lines(record.trailers).find(is_its);
        let mention = Mention {
            sha: record.sha.into(),
            short: record.short.into(),
            date: day_of(record.written, plan.zone),
            subject: record.subject.into(),
            trailer: trailer.map(|(name, _)| capitalized(name)),
            as_of: as_of(record.sha, its, record.trailers),
            verified: false,
        };
        (seconds(record.made), mention)
    };
    let mut of_each: HashMap<&ItemId, Vec<(&Naming<'_>, &BTreeSet<ItemId>)>> = HashMap::new();
    for record in &records {
        let named = theirs
            .iter()
            .zip(asked)
            .filter(|(its, _)| !its.is_disjoint(&record.ids));
        for (_, id) in named {
            if let Some(was) = meant.get(&(record.sha, id.clone())) {
                of_each.entry(id).or_default().push((record, was));
            }
        }
    }
    let each = asked.par_iter().map(|id| {
        let found = of_each.get(id).into_iter().flatten().take(limit);
        with_verified(
            root,
            plan.zone,
            found.map(|(record, was)| mention(record, was)).collect(),
        )
    });
    each.collect()
}

/// The trailers of each of these commits, in one call.
pub(crate) fn trailers_of(root: &Path, commits: &[&str]) -> HashMap<String, Vec<Trailer>> {
    let field = field();
    let said = log_of(root, commits, &format!("--format=%H{field}{TRAILERS_FORMAT}%x00")).unwrap_or_default();
    let each = said
        .split(RECORD)
        .filter_map(|r| r.trim_matches('\n').split_once(field));
    let trailers = |lines: &str| {
        let one = |(name, value): (&str, &str)| Trailer {
            name: name.to_owned(),
            value: value.to_owned(),
        };
        trailer_lines(lines).map(one).collect()
    };
    each.map(|(sha, lines)| (sha.to_owned(), trailers(lines))).collect()
}

fn seconds(time: &str) -> i64 {
    time.trim().parse().unwrap_or_default()
}

/// The same with the commits that some of them name as verified, which may not mention the item themselves: in
/// git's order, by when each was committed, and after those that name it. Each comes with that time.
fn with_verified(root: &Path, zone: &TimeZone, mut found: Vec<(i64, Mention)>) -> Vec<Mention> {
    let named = found.iter().flat_map(|(_, m)| &m.as_of).filter_map(|a| a.sha.clone());
    for sha in named.collect::<BTreeSet<String>>() {
        if let Some((_, mention)) = found.iter_mut().find(|(_, m)| m.sha == sha) {
            mention.verified = true;
            continue;
        }
        let field = field();
        let format = format!("--format=%ct{field}%h{field}%at{field}%s");
        let said = git::output(Some(root), &["log", "-1", &format, &sha]).unwrap_or_default();
        let parts: Vec<&str> = said.trim_end().splitn(4, field).collect();
        let [made, short, date, subject] = parts.as_slice() else {
            continue;
        };
        let (made, mention) = (
            seconds(made),
            Mention {
                short: (*short).into(),
                date: day_of(date, zone),
                subject: (*subject).into(),
                trailer: None,
                as_of: Vec::new(),
                verified: true,
                sha,
            },
        );
        let after = found
            .iter()
            .rposition(|(_, m)| names(m, &mention.sha))
            .map_or(0, |at| at + 1);
        let older = found.iter().skip(after).position(|(then, m)| {
            // Several can be made in one second.
            *then < made || (*then == made && comes_before(root, &m.sha, &mention.sha))
        });
        found.insert(older.map_or(found.len(), |at| after + at), (made, mention));
    }
    found.into_iter().map(|(_, m)| m).collect()
}

/// Whether one says that an item was verified as of the other.
fn names(mention: &Mention, sha: &str) -> bool {
    mention.as_of.iter().any(|a| a.sha.as_deref() == Some(sha))
}

/// The names of the files that had an id in a commit, for each commit and id asked about; none where no file
/// had it. A few git calls, however many are asked, and nothing is fetched for them.
pub(crate) fn files_with(
    top: &Path,
    plan_dir: &str,
    ids: &Ids,
    asked: &[(&str, ItemId)],
) -> Result<Vec<Vec<String>>, GitError> {
    if asked.is_empty() {
        return Ok(Vec::new());
    }
    // What a commit's own tree has settles it, and for a few that's quicker than what every commit before them added.
    if asked.len() <= FEW {
        let mut out = held_then(top, plan_dir, ids, asked)?;
        let nowhere = |held: &&mut Vec<String>| held.is_empty();
        let unsure = asked.iter().zip(&out).filter(|(_, held)| held.is_empty());
        let unsure: Vec<(&str, ItemId)> = unsure.map(|(one, _)| one.clone()).collect();
        let ever = only_ever(top, plan_dir, ids, &unsure);
        for (held, only) in out.iter_mut().filter(nowhere).zip(ever) {
            held.extend(only);
        }
        return Ok(out);
    }
    // Nearly every id has only ever been one file's, and then there's nothing more to ask.
    let only = only_ever(top, plan_dir, ids, asked);
    let unsure = asked.iter().zip(&only).filter(|(_, only)| only.is_none());
    let unsure: Vec<(&str, ItemId)> = unsure.map(|(one, _)| one.clone()).collect();
    let mut found = held_then(top, plan_dir, ids, &unsure)?.into_iter();
    let each = only.into_iter();
    Ok(each
        .map(|only| only.map_or_else(|| found.next().unwrap_or_default(), |name| vec![name]))
        .collect())
}

/// How many are asked of each commit's own tree.
const FEW: usize = 4096;

/// For each of these ids, the name of the one file that has had it, in these commits, HEAD, and all before them; none if
/// several have, or none.
fn only_ever(top: &Path, plan_dir: &str, ids: &Ids, asked: &[(&str, ItemId)]) -> Vec<Option<String>> {
    if asked.is_empty() {
        return Vec::new();
    }
    let mut had: HashMap<&str, Vec<&str>> = asked.iter().map(|(_, id)| (id.as_str(), Vec::new())).collect();
    let ever = EverNamed::read(top, plan_dir, ids, &asked.iter().map(|(commit, _)| *commit).collect());
    for name in ever.iter().flat_map(EverNamed::all) {
        if let Some(had) = ids.split_name(name).and_then(|(id, _)| had.get_mut(id)) {
            had.push(name);
        }
    }
    let only = |id: &ItemId| match had.get(id.as_str()).map(Vec::as_slice) {
        Some([name]) => Some((*name).to_owned()),
        _ => None,
    };
    asked.iter().map(|(_, id)| only(id)).collect()
}

/// The same, by each commit's own tree: an id's file can only be in one directory, which many commits share.
fn held_then(top: &Path, plan_dir: &str, ids: &Ids, asked: &[(&str, ItemId)]) -> Result<Vec<Vec<String>>, GitError> {
    if asked.is_empty() {
        return Ok(Vec::new());
    }
    let directories =
        |(commit, id): &(&str, ItemId)| [TASKS, ARCHIVE].map(|t| format!("{commit}:{plan_dir}/{t}/{}", ids.bucket(id)));
    let trees = trees_with_env(
        top,
        &asked.iter().flat_map(directories).collect::<Vec<_>>(),
        &git::FETCHING_NOTHING,
    )?;
    let each: Vec<&str> = trees
        .iter()
        .flatten()
        .map(String::as_str)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let held: HashMap<&str, Vec<String>> = each.iter().copied().zip(listed(top, &each)?).collect();
    let found = asked.iter().zip(trees.chunks(2)).map(|((_, id), trees)| {
        let names = trees.iter().flatten().filter_map(|t| held.get(t.as_str())).flatten();
        names
            .filter(|n| ids.split_name(n).is_some_and(|(i, _)| i == id.as_str()))
            .cloned()
            .collect()
    });
    Ok(found.collect())
}

/// The names in a tree object as git stores it: each entry's mode, a space, its name, NUL, and what it's the
/// name of, in this many bytes.
fn names_in_tree(mut tree: &[u8], hash: usize) -> Vec<String> {
    let mut out = Vec::new();
    while let Some(end) = tree.iter().position(|b| *b == 0) {
        let (entry, rest) = tree.split_at(end);
        let name = entry
            .iter()
            .position(|b| *b == b' ')
            .and_then(|at| entry.get(at + 1..))
            .unwrap_or_default();
        out.push(String::from_utf8_lossy(name).into_owned());
        tree = rest.get(hash + 1..).unwrap_or_default();
    }
    out
}

/// `git log`, with these options, of what `Lately` says.
pub(crate) fn log_lately<'a>(options: &[&'a str], lately: &'a [String]) -> Vec<&'a str> {
    let lately = lately.iter().map(String::as_str);
    ["log"]
        .into_iter()
        .chain(options.iter().copied())
        .chain(lately)
        .chain(["--"])
        .collect()
}

// -- stale work -----------------------------------------------------------------------------------

/// Ids with any activity since a date: a commit that mentions one, or changes its file, or an
/// uncommitted change to its file. One `git log`, bounded by the date. None without git.
pub(crate) fn active_since(
    root: &Path,
    lately: &[String],
    history: &dyn History,
    plan: Known<'_>,
) -> Option<HashSet<ItemId>> {
    let field = field();
    let format = format!("--format=%x00%H{field}%B{field}");
    let (log, status) = rayon::join(
        || git::output(Some(root), &log_lately(&["--name-only", &format], lately)).ok(),
        || git::output(Some(root), &["status", "--porcelain", "--", "."]).ok(),
    );
    let (log, status) = (log?, status?);
    let of_path = |path: &str| id_in_path(path).and_then(|_| plan.names.id_of(path.rsplit('/').next()?));
    let (mut out, mut asked) = (HashSet::new(), Vec::new());
    for record in log.split(RECORD) {
        let (said, names) = record.rsplit_once(field).unwrap_or(("", record));
        let (sha, body) = said.split_once(field).unwrap_or_default();
        asked.extend(ids_in(plan.ids, body).into_iter().map(|id| (sha, id)));
        out.extend(names.lines().filter_map(of_path));
    }
    out.extend(history.meant(plan, &asked).into_iter().flatten());
    out.extend(status.lines().filter_map(|line| of_path(text::slice_from(line, 3))));
    Some(out)
}

/// When each commit since a time that names an item was written, other than merges, oldest first. That stays as it
/// was when a commit is rebased, so work isn't taken for later than it is.
pub(crate) fn named_since(
    root: &Path,
    lately: &[String],
    history: &dyn History,
    plan: Known<'_>,
) -> HashMap<ItemId, Vec<Timestamp>> {
    let field = field();
    let format = format!("--format=%H{field}%at{field}%B%x00");
    let Ok(log) = git::output(Some(root), &log_lately(&["--no-merges", &format], lately)) else {
        return HashMap::new();
    };
    let (mut asked, mut times) = (Vec::new(), Vec::new());
    for record in log.split(RECORD) {
        let mut parts = record.trim_start_matches('\n').splitn(3, field);
        let (Some(sha), Some(at), Some(body)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let Some(at) = at.parse().ok().and_then(|s| Timestamp::from_second(s).ok()) else {
            continue;
        };
        let ids: BTreeSet<ItemId> = ids_in(plan.ids, body).into_iter().collect();
        for id in ids {
            asked.push((sha, id));
            times.push(at);
        }
    }
    let mut out: HashMap<ItemId, Vec<Timestamp>> = HashMap::new();
    for (id, at) in history.meant(plan, &asked).into_iter().zip(times) {
        if let Some(id) = id {
            out.entry(id).or_default().push(at);
        }
    }
    out.values_mut().for_each(|all| all.sort_unstable());
    out
}

/// When a day starts in a zone.
pub(crate) fn start_of(date: Date, zone: &TimeZone) -> Timestamp {
    date.to_zoned_datetime(zone.clone())
        .map(|z| z.timestamp())
        .unwrap_or_default()
}

/// The day that a time falls on in a zone, from seconds as git gives them: `%at`.
pub(crate) fn day_of(seconds: &str, zone: &TimeZone) -> String {
    let time = seconds
        .parse()
        .ok()
        .and_then(|s| Timestamp::from_second(s).ok())
        .unwrap_or_default();
    time.to_zoned_datetime(zone.clone()).date().to_string()
}

/// The day that a time falls on in a zone.
pub(crate) fn date_of(time: Timestamp, zone: &TimeZone) -> Date {
    time.to_zoned_datetime(zone.clone()).date()
}

/// A time as git reads one. It reads none before 1970.
pub(crate) fn for_git(time: Timestamp) -> String {
    time.max(Timestamp::UNIX_EPOCH)
        .strftime("%Y-%m-%dT%H:%M:%S+00:00")
        .to_string()
}

// -- reverted work ------------------------------------------------------------------------------

/// The commits a message says it reverts, as git revert writes them.
pub fn reverts(body: &str) -> impl Iterator<Item = &str> {
    body.lines().filter_map(|line| {
        let rest = line.strip_prefix("This reverts commit ")?;
        let end = rest
            .find(|c: char| !matches!(c, '0'..='9' | 'a'..='f'))
            .unwrap_or(rest.len());
        (7..=64).contains(&end).then(|| text::slice_to(rest, end))
    })
}

/// What was reverted lately, each by its revert, in one `git log`.
pub(crate) fn reverted(root: &Path, lately: &[String]) -> Vec<Revert> {
    let field = field();
    let format = format!("--format=%x00%H{field}%B");
    let which = ["--extended-regexp", "--grep=^This reverts commit [0-9a-f]+", &format];
    let Ok(log) = git::output(Some(root), &log_lately(&which, lately)) else {
        return Vec::new();
    };
    let each = log.split(RECORD).filter_map(|r| r.split_once(field));
    let mut out: Vec<Revert> = each
        .flat_map(|(sha, body)| {
            reverts(body).map(|target| Revert {
                by: sha.to_owned(),
                undid: target.to_owned(),
            })
        })
        .collect();
    // `git revert --reference` names the commit by a short sha.
    let is_short = |target: &str| target.len() < 40;
    let mut input: String = out
        .iter()
        .filter(|r| is_short(&r.undid))
        .flat_map(|r| [&r.undid, "\n"])
        .collect();
    if !input.is_empty() {
        input.shrink_to_fit();
        let asked = git::output_with_input(
            Some(root),
            &["cat-file", "--batch-check=%(objectname)"],
            Some(input.as_bytes()),
        );
        let Ok(full) = asked else { return out };
        for (revert, line) in out.iter_mut().filter(|r| is_short(&r.undid)).zip(full.lines()) {
            if !line.contains(' ') {
                line.clone_into(&mut revert.undid); // else it's missing, or could be several
            }
        }
    }
    out
}

// -- the plan at any commit -----------------------------------------------------------------------

/// The plan's Markdown files in a commit, by path relative to the plan directory, each with its
/// content's id: what's there, and whether two commits differ in it, without reading any.
pub(crate) fn tree_blobs(rev: &str, top: &Path, plan_dir: &str) -> Result<BTreeMap<String, String>, GitError> {
    let inside = format!("{plan_dir}/");
    let listed = git::output(Some(top), &["ls-tree", "-r", "-z", "--full-tree", rev, "--", &inside])?;
    let entry = |entry: &str| {
        let (meta, path) = entry.split_once('\t')?;
        let path = path.strip_prefix(&inside).filter(|p| p.ends_with(".md"))?;
        Some((path.to_owned(), meta.split_whitespace().nth(2)?.to_owned()))
    };
    Ok(listed.split('\0').filter_map(entry).collect())
}

/// The plan's Markdown files in a commit, and what they hold.
pub(crate) fn read_tree(rev: &str, top: &Path, plan_dir: &str) -> Result<Overlay, GitError> {
    let blobs = tree_blobs(rev, top, plan_dir)?;
    let names: Vec<&str> = blobs.values().map(String::as_str).collect();
    let held = read_objects(&names, top)?;
    Ok(blobs
        .into_keys()
        .map(Place::from)
        .zip(held)
        .filter(|(_, data)| data.is_some())
        .collect())
}

/// Which of these plan files some remote branch has, as of the last fetch (which a pull has just done).
pub(crate) fn published<'f>(top: &Path, plan_dir: &str, places: &[&'f str]) -> Result<HashSet<&'f str>, GitError> {
    let refs = git::output(Some(top), &["for-each-ref", "--format=%(objectname)", "refs/remotes"])?;
    let refs: BTreeSet<&str> = refs.split_whitespace().collect();
    held_by(top, plan_dir, &refs, places)
}

/// Which of these plan files any of these commits has. One git call, however many.
pub(crate) fn held_by<'f>(
    top: &Path,
    plan_dir: &str,
    commits: &BTreeSet<&str>,
    places: &[&'f str],
) -> Result<HashSet<&'f str>, GitError> {
    // It's asked a line at a time, so a name of two lines would be two questions.
    let places = places.iter().filter(|p| !p.contains('\n'));
    let asks: Vec<(&str, &str)> = places.flat_map(|p| commits.iter().map(|c| (*p, *c))).collect();
    if asks.is_empty() {
        return Ok(HashSet::new());
    }
    let input: String = asks
        .iter()
        .map(|(place, rev)| format!("{rev}:{plan_dir}/{place}\n"))
        .collect();
    let said = git::output_with_input(Some(top), &["cat-file", "--batch-check"], Some(input.as_bytes()))?;
    Ok(asks
        .iter()
        .zip(said.lines())
        .filter(|(_, line)| !line.ends_with(" missing"))
        .map(|((place, _), _)| *place)
        .collect())
}

/// The tree objects of these names, such as `main:.plan`; None for one that isn't there. One git call.
pub fn trees(top: &Path, names: &[String]) -> Result<Vec<Option<String>>, GitError> {
    trees_with_env(top, names, &[])
}

/// The same, with None also for one that a clone with only part of its objects would have to fetch.
fn trees_here(top: &Path, names: &[String]) -> Result<Vec<Option<String>>, GitError> {
    trees_with_env(top, names, &git::FETCHING_NOTHING)
}

fn trees_with_env(top: &Path, names: &[String], env: &[(&str, &str)]) -> Result<Vec<Option<String>>, GitError> {
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let input: String = names.iter().flat_map(|n| [n, "\n"]).collect();
    let said = git::output_with_env(Some(top), &["cat-file", "--batch-check"], Some(input.as_bytes()), env)?;
    let tree = |line: &str| {
        line.split_once(' ')
            .filter(|(_, rest)| rest.starts_with("tree "))
            .map(|(sha, _)| sha.to_owned())
    };
    Ok(said.lines().map(tree).collect())
}

/// The names in each of these trees.
fn listed(top: &Path, trees: &[&str]) -> Result<Vec<Vec<String>>, GitError> {
    let held = read_objects_here(trees, top)?;
    Ok(trees
        .iter()
        .zip(held)
        .map(|(sha, data)| names_in_tree(&data.unwrap_or_default(), sha.len() / 2))
        .collect())
}

/// How far past the plan's own ids another branch's can be, and still be where the next ones are counted from.
const REACH: u64 = 1 << 16;

/// The highest number in an id that a branch, a remote's branch, a stash or another worktree has. Ids go up, so
/// only the last directory of each is looked in.
pub(crate) fn highest(top: &Path, plan_dir: &str, ids: &Ids, here: u64) -> u64 {
    let within = |n: &u64| *n <= here + REACH;
    let ask = |args: &[&str]| git::output(Some(top), args).unwrap_or_default();
    let refs = ask(&["for-each-ref", "--format=%(objectname)", "refs/heads", "refs/remotes"]);
    let stashes = ask(&["log", "--walk-reflogs", "--format=%H", "refs/stash", "--"]);
    // What wasn't tracked is in a stash's third parent.
    let commits = refs
        .lines()
        .map(str::to_owned)
        .chain(stashes.lines().flat_map(|s| [s.to_owned(), format!("{s}^3")]));
    let directories: Vec<String> = commits
        .collect::<BTreeSet<_>>()
        .iter()
        .flat_map(|c| [TASKS, ARCHIVE].map(|t| format!("{c}:{plan_dir}/{t}")))
        .collect();
    let last = |buckets: &[String]| -> Option<String> {
        // checked: a long name's high bits would be lost by a shift, leaving a small number that passes.
        let number = |b: &String| {
            u64::from_str_radix(b, 16)
                .ok()
                .filter(|n| n.checked_mul(256).is_some_and(|first| within(&first)))
        };
        buckets
            .iter()
            .filter_map(|b| Some((number(b)?, b)))
            .max()
            .map(|(_, b)| b.clone())
    };
    let of_names = |names: &[String]| {
        names
            .iter()
            .filter_map(|n| ids.number(ids.split_name(n)?.0))
            .filter(within)
            .max()
    };
    let committed = || -> Result<Option<u64>, GitError> {
        let found: BTreeSet<String> = trees_here(top, &directories)?.into_iter().flatten().collect();
        let found: Vec<&str> = found.iter().map(String::as_str).collect();
        let buckets: Vec<String> = found
            .iter()
            .zip(listed(top, &found)?)
            .filter_map(|(tree, names)| Some(format!("{tree}:{}", last(&names)?)))
            .collect();
        let buckets: BTreeSet<String> = trees_here(top, &buckets)?.into_iter().flatten().collect();
        let names = listed(top, &buckets.iter().map(String::as_str).collect::<Vec<_>>())?;
        Ok(names.iter().filter_map(|n| of_names(n)).max())
    };
    let on_disk = |directory: &Path| -> Vec<String> {
        fs::read_dir(directory)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok()) // check tells of the others
            .collect()
    };
    let others = ask(&["worktree", "list", "--porcelain"]);
    let others = others
        .lines()
        .filter_map(|l| l.strip_prefix("worktree "))
        .map(Path::new)
        .filter(|w| *w != top);
    let others = others.filter_map(|w| {
        let tasks = w.join(plan_dir).join(TASKS);
        of_names(&on_disk(&tasks.join(last(&on_disk(&tasks))?)))
    });
    committed().ok().flatten().into_iter().chain(others).max().unwrap_or(0)
}

/// The plan's files that one tree has and another hasn't, by place.
#[derive(Debug, Default, Clone)]
pub(crate) struct Differ {
    pub gone: Vec<String>,
    pub new: Vec<String>,
}

impl Differ {
    /// The ids that a file had in the first, and another has in the second.
    pub(crate) fn given_to_others(&self) -> BTreeSet<String> {
        let id = |place: &String| split_any_name(place.rsplit('/').next()?).map(|(_, id, _)| id.to_owned());
        let new: HashSet<String> = self.new.iter().filter_map(id).collect();
        self.gone.iter().filter_map(id).filter(|id| new.contains(id)).collect()
    }

    /// Whether an item in what's gone may be one in what's new, with another id.
    pub(crate) fn may_be_renumbered(&self) -> bool {
        let slug = |place: &String| {
            split_any_name(place.rsplit('/').next()?).map(|(_, id, slug)| (slug.to_owned(), id.to_owned()))
        };
        let gone: HashMap<String, String> = self.gone.iter().filter_map(slug).collect();
        self.new
            .iter()
            .filter_map(slug)
            .any(|(slug, id)| gone.get(&slug).is_some_and(|was| *was != id))
    }
}

/// What's in the second of each two trees and not in the first, and the other way around. One git call.
pub(crate) fn differing(top: &Path, pairs: &[(String, String)]) -> Result<Vec<Differ>, GitError> {
    if pairs.is_empty() {
        return Ok(Vec::new());
    }
    let input: String = pairs.iter().map(|(a, b)| format!("{a} {b}\n")).collect();
    let args = [
        "diff-tree",
        "--stdin",
        "-r",
        "--no-renames",
        "--name-status",
        "--diff-filter=AD",
    ];
    let said = git::output_with_input(Some(top), &args, Some(input.as_bytes()))?;
    // Each is under a line with its two trees, left out if they're the same.
    let mut out = vec![Differ::default(); pairs.len()];
    let mut at: Option<&str> = None;
    for line in said.lines() {
        match line.split_once('\t') {
            None => at = Some(line),
            Some((how, place)) => {
                let these = pairs
                    .iter()
                    .zip(&mut out)
                    .filter(|((a, b), _)| at.is_some_and(|l| l.split_once(' ') == Some((a, b))));
                for (_, differ) in these {
                    if how == "A" {
                        differ.new.push(place.to_owned())
                    } else {
                        differ.gone.push(place.to_owned())
                    }
                }
            }
        }
    }
    Ok(out)
}

/// What these git objects hold, by id or `rev:path`; None for one that doesn't exist. By id is much
/// faster in a big plan: a path is looked up in its tree each time. One git call.
pub(crate) fn read_objects(names: &[&str], top: &Path) -> Result<Vec<Option<Vec<u8>>>, GitError> {
    read_objects_with_env(names, top, &[])
}

/// The same, with None also for one that a clone with only part of its objects would have to fetch.
pub(crate) fn read_objects_here(names: &[&str], top: &Path) -> Result<Vec<Option<Vec<u8>>>, GitError> {
    read_objects_with_env(names, top, &git::FETCHING_NOTHING)
}

fn read_objects_with_env(names: &[&str], top: &Path, env: &[(&str, &str)]) -> Result<Vec<Option<Vec<u8>>>, GitError> {
    if names.is_empty() {
        return Ok(Vec::new());
    }
    // It's asked a line at a time, so a name of two lines would be two questions.
    let is_asked = |name: &str| !name.contains('\n');
    let input: String = names.iter().filter(|n| is_asked(n)).flat_map(|n| [n, "\n"]).collect();
    let done = git::run_with_env(Some(top), &["cat-file", "--batch"], Some(input.as_bytes()), env)?;
    let mut rest = done.stdout.as_slice();
    let mut next = || {
        let end = rest.iter().position(|b| *b == b'\n')?;
        let (header, after) = rest.split_at_checked(end)?;
        let after = after.get(1..).unwrap_or_default();
        if header.ends_with(b" missing") {
            rest = after;
            return None;
        }
        let size = std::str::from_utf8(header).ok()?.rsplit(' ').next()?.parse().ok()?;
        let (data, after) = after.split_at_checked(size)?;
        rest = after.get(1..).unwrap_or_default();
        Some(data.to_vec())
    };
    Ok(names.iter().map(|n| is_asked(n).then(&mut next)?).collect())
}

// -- someone's commits ----------------------------------------------------------------------------

/// Commits by any of these emails lately, newest first. None without git.
pub(crate) fn authored(
    root: &Path,
    zone: &TimeZone,
    emails: &[String],
    lately: &[String],
    limit: usize,
) -> Vec<Mention> {
    if emails.is_empty() {
        return Vec::new();
    }
    let field = field();
    let mut args: Vec<String> = ["--no-merges", "--regexp-ignore-case", "--fixed-strings"]
        .map(str::to_owned)
        .to_vec();
    args.push(format!("--format=%H{field}%h{field}%at{field}%s%x00"));
    // Several --author match any of them; fixed strings, since an address like 1+ana@x.com isn't a pattern.
    args.extend(emails.iter().map(|e| format!("--author=<{e}>")));
    args.push(format!("--max-count={limit}"));
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let Ok(out) = git::output(Some(root), &log_lately(&args, lately)) else {
        return Vec::new();
    };
    let found = out.split(RECORD).filter_map(|record| {
        let mut parts = record.trim_matches('\n').splitn(4, field);
        let mut next = || parts.next().map(str::to_owned);
        Some(Mention {
            sha: next()?,
            short: next()?,
            date: day_of(&next()?, zone),
            subject: next()?,
            trailer: None,
            as_of: Vec::new(),
            verified: false,
        })
    });
    found.collect()
}

/// When each commit by any of these emails was made, on any branch, newest first.
pub(crate) fn times_of(root: &Path, emails: &[String]) -> Vec<Timestamp> {
    if emails.is_empty() {
        return Vec::new();
    }
    let options = "log --branches --remotes --regexp-ignore-case --fixed-strings --format=%at";
    let mut args: Vec<String> = options.split(' ').map(str::to_owned).collect();
    args.extend(emails.iter().map(|e| format!("--author=<{e}>")));
    args.push("HEAD".to_owned());
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = git::output(Some(root), &args).unwrap_or_default();
    let read = |line: &str| Timestamp::from_second(line.trim().parse().ok()?).ok();
    let mut out: Vec<Timestamp> = out.lines().filter_map(read).collect();
    out.sort_unstable_by(|a, b| b.cmp(a));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverts_are_read_as_git_writes_them() {
        let body = "Revert x\n\nThis reverts commit 0123456789abcdef.\nSee This reverts commit 0123456789.\n";
        assert_eq!(reverts(body).collect::<Vec<_>>(), ["0123456789abcdef"]);
    }

    #[test]
    fn trailer_names_are_capitalized() {
        assert_eq!(capitalized("fIXES"), "Fixes");
        assert_eq!(
            std::collections::HashMap::from([trailer_lines("Fixes: T1 \n\nx").next().unwrap_or_default()]).get("Fixes"),
            Some(&"T1")
        );
    }
}
