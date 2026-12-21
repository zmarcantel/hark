//! What each task file said, as it was last read, kept in `.git/hark/`.
//!
//! Reading a file and its YAML is nearly all the work of loading a plan; how the items relate is
//! worked out in a moment. So only what files say is kept, each with its file's times, size and
//! inode, and a file is read again when any of those changed. It's never wrong, only behind; it
//! starts over when anything else it depends on changes, and losing it costs one slower load.

use std::{
    collections::HashMap,
    env, fs,
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

use rayon::prelude::*;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::listing::{self, Listing, list};
use crate::{
    NAME,
    format::characters::folded,
    format::ids::Ids,
    format::parse::{Facts, body_of, read_facts},
    format::place::TASKS,
    git,
    plan::report::Severity,
    plan::{Files, TaskFile},
    storage::files::{self, Stamp},
    storage::platform,
    storage::{Bodies, Kept, Wanted},
};

/// Below this many files, reading them all is as quick. HARK_STORE_FROM changes it, as tests do for
/// a store in a small plan, here and in what git's hooks start.
static STORE_FROM: OnceLock<usize> = OnceLock::new();
const THRESHOLD: usize = 500;

/// Raised whenever what's kept changes shape or meaning.
const SCHEMA: u32 = 3;
/// How many files are kept, and read back, as one piece: several threads each take some.
const PIECE: usize = 2048;

#[derive(Serialize, Deserialize)]
struct Entry {
    name: String,
    stamp: Stamp,
    facts: Arc<Facts>,
}

fn threshold() -> usize {
    // A typo there breaks nothing.
    *STORE_FROM.get_or_init(|| {
        env::var(crate::variable!("STORE_FROM"))
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(THRESHOLD)
    })
}

/// Everything the entries depend on besides their files: this program itself, by its version and its own
/// file's size and times, so that an upgrade starts over, and the plan's prefix, which says what an id is.
fn salt(ids: &Ids) -> String {
    // When it was put there as well as when it's said to be from: some packages set that to one day for all.
    let program = env::current_exe()
        .and_then(fs::metadata)
        .map(|m| (m.len(), m.modified().ok(), platform::trace(&m).changed));
    format!(
        "{NAME} {} {SCHEMA} {} {program:?}",
        env!("CARGO_PKG_VERSION"),
        ids.prefix
    )
}

fn sum(piece: &[u8]) -> [u8; 8] {
    let mut hasher = DefaultHasher::new();
    hasher.write(piece);
    hasher.finish().to_le_bytes()
}

/// What a file in `.git/hark/` keeps of a plan.
#[derive(Debug, Clone, Copy)]
enum Keeps {
    Facts,
    Bodies,
}

/// Where this plan's store is: worktrees share a `.git/`, and each has its own plan.
/// So does each version of the program: two in use at once would each write over the other's, every time.
fn path_of(root: &Path, keeps: Keeps, salt: &str) -> Option<PathBuf> {
    let name = match keeps {
        Keeps::Facts => "plan",
        Keeps::Bodies => "text",
    };
    let mut hasher = DefaultHasher::new();
    fs::canonicalize(root).ok()?.hash(&mut hasher);
    let root_is = hasher.finish();
    salt.hash(&mut hasher);
    Some(
        git::cache_dir(root)
            .ok()?
            .join(format!("{name}-{root_is:016x}-{:016x}", hasher.finish())),
    )
}

/// Leave only the latest few versions' stores for this plan: one that's no longer in use writes none.
fn clear_old(path: &Path) {
    const MOST: usize = 3;
    let Some((of, _)) = path
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.rsplit_once('-'))
    else {
        return;
    };
    // Those from before each version had its own have just the plan's part.
    let is_one = |name: &str| name == of || name.rsplit_once('-').is_some_and(|(o, _)| o == of);
    let beside = path
        .parent()
        .and_then(|d| fs::read_dir(d).ok())
        .into_iter()
        .flatten()
        .flatten();
    let stores = beside.filter(|e| e.file_name().to_str().is_some_and(is_one));
    let mut stores: Vec<_> = stores
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    stores.sort_by_key(|s| std::cmp::Reverse(s.0));
    for (_, old) in stores.into_iter().skip(MOST) {
        let _ = files::remove_own(&old); // another command may have been first
    }
}

/// What the plan's files say, reading only those that changed since the store saw them.
pub(super) fn read(root: &Path, ids: &Ids) -> (Files, Kept) {
    let may_be_big = listing::buckets(root) * 256 >= threshold();
    let salt = salt(ids);
    // What's kept is read while the files are listed: each is mostly waiting for the disk.
    let (listed, (store, known)) = rayon::join(
        || list(root, ids, may_be_big),
        || {
            let store = may_be_big.then(|| path_of(root, Keeps::Facts, &salt)).flatten();
            let known: Vec<Entry> = store.as_deref().and_then(|path| load(path, &salt)).unwrap_or_default();
            (store, known)
        },
    );
    let mut out = listed.files;
    let is_big = listed.tasks.len() >= threshold();
    let (store, known) = if is_big { (store, known) } else { (None, Vec::new()) };
    let before = known.len();
    let tasks = root.join(TASKS);
    // Both are by name, in order, so they're gone through side by side.
    let mut known = known.into_iter().peekable();
    let matched: Vec<(Listing, Option<Arc<Facts>>)> = listed
        .tasks
        .into_iter()
        .map(|file| {
            while known.next_if(|e| e.name < file.name).is_some() {}
            let entry = known
                .next_if(|e| e.name == file.name)
                .filter(|e| Some(e.stamp) == file.stamp);
            (file, entry.map(|e| e.facts))
        })
        .collect();
    let read: Vec<Loaded> = matched
        .into_par_iter()
        .filter_map(|(Listing { bucket, name, stamp }, facts)| {
            if let Some(facts) = facts {
                return Some(Loaded {
                    name,
                    file: TaskFile { bucket, facts, stamp },
                    fresh: false,
                });
            }
            let stamp = stamp.filter(|_| store.is_some());
            let path = tasks.join(&bucket).join(&name);
            // The stamp is from before this: a change in between leaves one that no longer matches.
            let (facts, stamp) = match files::read(&path) {
                Ok(Some(data)) => (read_facts(&data, &name, ids), stamp),
                Ok(None) => return None, // gone since it was listed
                // With no stamp it isn't kept: it may be readable the next time, with nothing about it changed.
                Err(e) => (
                    Facts {
                        problems: vec![(Severity::Error, format!("can't read it: {}", e.reason()))],
                        ..Facts::default()
                    },
                    None,
                ),
            };
            Some(Loaded {
                name,
                file: TaskFile {
                    bucket,
                    facts: Arc::new(facts),
                    stamp,
                },
                fresh: true,
            })
        })
        .collect();
    let kept = Kept {
        stored: store.is_some(),
        read: read.iter().filter(|l| l.fresh).count(),
    };
    if let Some(path) = store.filter(|_| kept.read > 0 || read.len() != before) {
        let entries: Vec<Entry> = read
            .iter()
            .filter_map(|Loaded { name, file, .. }| {
                Some(Entry {
                    name: name.clone(),
                    stamp: file.stamp?,
                    facts: Arc::clone(&file.facts),
                })
            })
            .collect();
        // With nowhere to write, as on a read-only disk, each load is a slow one, and right.
        let _ = save(&path, &salt, &entries);
    }
    out.tasks = read.into_iter().map(|l| (l.name, l.file)).collect();
    (out, kept)
}

/// What's kept in a file: its salt, then pieces, each with its length and sum first. None if it's missing, another
/// version's, or damaged.
fn load<T: DeserializeOwned + Send>(path: &Path, salt: &str) -> Option<Vec<T>> {
    decode(&fs::read(path).ok()?, salt)
}

/// What `encode` made of these entries, or None for anything else: a byte changed anywhere, or another
/// salt.
fn decode<T: DeserializeOwned + Send>(data: &[u8], salt: &str) -> Option<Vec<T>> {
    let mut rest = data.strip_prefix(salt.as_bytes())?.strip_prefix(b"\n")?;
    let mut pieces = Vec::new();
    while !rest.is_empty() {
        let (length, after) = rest.split_first_chunk::<8>()?;
        let (sum, after) = after.split_first_chunk::<8>()?;
        let (piece, after) = after.split_at_checked(usize::try_from(u64::from_le_bytes(*length)).ok()?)?;
        pieces.push((sum, piece));
        rest = after;
    }
    let pieces: Vec<Vec<T>> = pieces
        .into_par_iter()
        .map(|(had, p)| (*had == sum(p)).then(|| postcard::from_bytes(p).ok())?)
        .collect::<Option<_>>()?;
    Some(pieces.into_iter().flatten().collect())
}

/// A task file as the load found it.
struct Loaded {
    name: String,
    file: TaskFile,
    /// Read from disk now, not known from the cache.
    fresh: bool,
}

fn save<T: Serialize + Sync>(path: &Path, salt: &str, entries: &[T]) -> io::Result<()> {
    files::write_own(path, &encode(salt, entries)?)?;
    clear_old(path);
    Ok(())
}

/// The salt, then the entries in pieces that are read at once, each with its length and its sum.
fn encode<T: Serialize + Sync>(salt: &str, entries: &[T]) -> io::Result<Vec<u8>> {
    let pieces: Vec<Vec<u8>> = entries
        .par_chunks(PIECE)
        .map(|p| postcard::to_allocvec(p).map_err(io::Error::other))
        .collect::<io::Result<_>>()?;
    let mut data = Vec::with_capacity(pieces.iter().map(|p| p.len() + 16).sum::<usize>() + salt.len() + 1);
    data.write_all(salt.as_bytes())?;
    data.write_all(b"\n")?;
    for piece in pieces {
        data.write_all(&(piece.len() as u64).to_le_bytes())?;
        data.write_all(&sum(&piece))?;
        data.write_all(&piece)?;
    }
    Ok(data)
}

/// So many files may have changed before the bodies are written again: reading that many each time is
/// quicker than writing them all.
const SLACK: usize = 256;

#[derive(Serialize, Deserialize)]
struct Body {
    name: String,
    stamp: Stamp,
    body: String,
}

/// What these files' bodies say, in lower case, for searching.
///
/// They're kept in a file of their own beside the facts, since reading every task file is nearly all that
/// a search costs. They're looked through from end to end: a plan of 60,000 items has some 25 MB of them,
/// which takes a few ms, so there's no index to keep right. Only searches read the file or write it, so
/// nothing else is slower for it.
pub(super) fn bodies(root: &Path, wanted: &[Wanted], ids: &Ids) -> Bodies {
    let salt = salt(ids);
    let Some(path) = (!wanted.is_empty())
        .then(|| path_of(root, Keeps::Bodies, &salt))
        .flatten()
    else {
        return Bodies::new();
    };
    let mut known: HashMap<String, Body> = load(&path, &salt)
        .unwrap_or_default()
        .into_iter()
        .map(|b: Body| (b.name.clone(), b))
        .collect();
    let before = known.len();
    let (mut entries, mut behind) = (Vec::with_capacity(wanted.len()), Vec::new());
    for file in wanted {
        match known.remove(&file.name).filter(|b| b.stamp == file.stamp) {
            Some(entry) => entries.push(entry),
            None => behind.push(file),
        }
    }
    // If a file changed since the plan was loaded, this reads what's newer than its stamp. The next load
    // has another stamp for it, so it's read again then.
    // One that can't be read isn't kept, so that it's tried again.
    let read = |file: &Wanted| {
        let body = folded(&body_of(&fs::read(root.join(&file.place)).ok()?));
        Some(Body {
            name: file.name.clone(),
            stamp: file.stamp,
            body,
        })
    };
    let changed = behind.len().max(before.saturating_sub(entries.len()));
    entries.par_extend(behind.into_par_iter().filter_map(read));
    if changed > SLACK || before == 0 {
        // With nowhere to write, as on a read-only disk, each search is a slow one, and right.
        let _ = save(&path, &salt, &entries);
    }
    entries.into_iter().map(|b| (b.name, (b.stamp, b.body))).collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::disallowed_methods, clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;

    #[test]
    fn a_damaged_or_other_store_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store");
        let file = dir.path().join("x");
        fs::write(&file, "x").unwrap();
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH)
            .unwrap();
        let ids = Ids::new("T");
        let facts = Arc::new(read_facts(b"---\nid: T00001\n---\n# T00001: x\n", "T00001-x.md", &ids));
        let now = std::time::SystemTime::now();
        let stamp = Stamp::from_metadata(&fs::metadata(&file).unwrap(), now);
        // A file just made is too new to trust the times of; then there's nothing to keep.
        let entries: Vec<Entry> = stamp
            .into_iter()
            .map(|stamp| Entry {
                name: "a".into(),
                stamp,
                facts: Arc::clone(&facts),
            })
            .collect();
        save(&path, "one", &entries).unwrap();
        assert_eq!(load::<Entry>(&path, "one").unwrap().len(), entries.len());
        assert!(load::<Entry>(&path, "two").is_none());
        let mut data = fs::read(&path).unwrap();
        data.extend([1, 2, 3]);
        fs::write(&path, data).unwrap();
        assert!(load::<Entry>(&path, "one").is_none());
    }

    #[test]
    fn a_changed_byte_anywhere_is_caught() {
        // Three pieces, the last one short, so that each part of the layout is there to change.
        let entries: Vec<u8> = (0..PIECE * 2 + 3).map(|n| n as u8).collect();
        let good = encode("salt", &entries).unwrap();
        assert_eq!(decode::<u8>(&good, "salt").unwrap(), entries);
        for at in 0..good.len() {
            let mut bad = good.clone();
            bad[at] ^= 1;
            assert_eq!(decode::<u8>(&bad, "salt"), None, "byte {at}");
        }
        assert_eq!(decode::<u8>(&good[..good.len() - 1], "salt"), None);
    }
}
